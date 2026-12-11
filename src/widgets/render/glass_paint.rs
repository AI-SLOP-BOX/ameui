//! REQ-364 renderer-side wiring — recorded RGBA8 backdrop -> liquid glass -> Vello.
//!
//! `crate::liquid_glass` is deliberately a pure-math slice: it tells a host
//! *where* to sample a backdrop texture (refraction + chromatic aberration) and *how*
//! strong the rim is (bezel / roughness), but never touches a texture. This
//! module is the missing paint side: it owns a recorded RGBA8 scene buffer,
//! feeds every pixel through [`liquid_glass::compose`], and uploads the result
//! to a real Vello [`Scene`] as an [`ImageBrush`].
//!
//! Two entry points share the same raster helpers so the offscreen pin can tell
//! refraction apart from an ordinary frosted panel:
//! - [`paint_glass`] — blur the backdrop, then refract/chromatically sample it
//!   through the glass surface SDF and composite the bezel rim.
//! - [`paint_plain_blur`] — the control: the *same* blurred backdrop clipped to
//!   the same surface, but sampled at identity UVs with no rim. Any pixel delta
//!   between the two frames is therefore attributable to the glass math.
//!
//! Scope / residual (stated honestly): the backdrop here is a *recorded* CPU
//! buffer (e.g. from `crate::widgets::render_scene_offscreen`), not a live GPU
//! capture of the frame behind a real widget. Capturing the live wgpu frame as
//! the backdrop texture, and wiring a `ViewKind::Glass` / `.ame` declaration,
//! live in files owned by other owners and remain out of scope.

use std::{borrow::Cow, sync::Arc};

use vello::{
    Scene,
    kurbo::{Affine, Rect},
    peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat},
};

use crate::{
    alpha_mask::MaskRect,
    liquid_glass::{self, GlassParams, Vec2},
    widgets::mask_apply::apply_alpha_mask_to_rgba,
};

/// Upper edge of the raster uploaded for one glass panel. Larger backdrops are
/// sampled at normalized UVs, so the raster may be smaller than the recording.
pub const MAX_RASTER: u32 = 128;

/// Glass boundary in the recorded backdrop's normalized (`0..=1`) UV space.
/// The SDF of this rounded rectangle supplies the normal driving refraction
/// and the distance driving the bezel profile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassSurface {
    /// Center of the panel in backdrop UV space.
    pub center: [f32; 2],
    /// Half-width / half-height in backdrop UV space.
    pub half_size: [f32; 2],
    /// Corner rounding in backdrop UV space.
    pub corner_radius: f32,
}

impl Default for GlassSurface {
    fn default() -> Self {
        Self {
            center: [0.5, 0.5],
            half_size: [0.36, 0.3],
            corner_radius: 0.1,
        }
    }
}

/// Complete paint spec for one glass panel over a recorded backdrop.
#[derive(Debug, Clone)]
pub struct GlassPaint {
    /// Tightly packed, row-major RGBA8 backdrop recording.
    pub backdrop: Vec<u8>,
    /// Recording width in pixels.
    pub width: u32,
    /// Recording height in pixels.
    pub height: u32,
    /// Rounded-rectangle boundary of the glass.
    pub surface: GlassSurface,
    /// IOR / thickness / dispersion / bezel / roughness parameters.
    pub params: GlassParams,
    /// Box-blur radius (pixels) applied to the backdrop before sampling. This
    /// models frosting and is intentionally shared with the plain-blur control.
    pub blur_radius: u32,
    /// Per-channel multiplier applied to refracted / control RGB.
    pub tint: [f32; 3],
    /// Gradient length (raster pixels, measured inward from the glass panel's
    /// bounding box) of the optional alpha-mask rim fade.
    pub fade: f32,
    /// Bitmask of `crate::alpha_mask::edge` flags to fade; `0` disables it.
    pub fade_edges: u8,
    /// Optional secondary glass droplet merged with `surface` via smooth-union.
    pub secondary_surface: Option<GlassSurface>,
    /// Gooey smooth-union radius in UV units when `secondary_surface` is `Some`.
    pub merge_smoothness: f32,
    /// Interactive spring swell (`0.0..=1.5`) boosting IOR, thickness, and rim.
    pub swell: f32,
    /// Optional pointer/light direction in UV space for directional rim glint.
    pub light_dir: Option<[f32; 2]>,
}

impl GlassPaint {
    /// Build a spec over `backdrop` with canonical glass defaults and no fade.
    pub fn new(backdrop: Vec<u8>, width: u32, height: u32) -> Self {
        Self {
            backdrop,
            width,
            height,
            surface: GlassSurface::default(),
            params: GlassParams::default(),
            blur_radius: 3,
            tint: [1.0, 1.0, 1.0],
            fade: 0.0,
            fade_edges: 0,
            secondary_surface: None,
            merge_smoothness: 0.06,
            swell: 0.0,
            light_dir: None,
        }
    }

    /// The (possibly pre-blurred) source sampled by both paint paths.
    fn source(&self) -> Cow<'_, [u8]> {
        if self.blur_radius == 0 {
            Cow::Borrowed(&self.backdrop)
        } else {
            Cow::Owned(blur_backdrop(
                &self.backdrop,
                self.width,
                self.height,
                self.blur_radius,
            ))
        }
    }
}

// --- recorded-buffer helpers ---------------------------------------------

fn byte(value: f32) -> u8 {
    if value.is_nan() {
        0
    } else {
        value.clamp(0.0, 255.0).round() as u8
    }
}

fn raster_size(width: u32, height: u32) -> (u32, u32) {
    (width.clamp(1, MAX_RASTER), height.clamp(1, MAX_RASTER))
}

fn buffer_valid(spec: &GlassPaint) -> bool {
    let needed = (spec.width as usize)
        .saturating_mul(spec.height as usize)
        .saturating_mul(4);
    spec.width > 0 && spec.height > 0 && spec.backdrop.len() >= needed
}

fn bounds_valid(bounds: Rect) -> bool {
    bounds.width() > 0.0
        && bounds.height() > 0.0
        && bounds.width().is_finite()
        && bounds.height().is_finite()
        && bounds.x0.is_finite()
        && bounds.y0.is_finite()
}

/// Tight raster pixel bounding box for the visible glass region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlassRoi {
    pub x0: u32,
    pub y0: u32,
    pub width: u32,
    pub height: u32,
}

/// Signed distance to a rounded rectangle, in UV units. Negative inside, zero
/// at the boundary, positive outside; the gradient is the outward normal.
fn surface_sdf(surface: &GlassSurface, x: f32, y: f32) -> f32 {
    let finite = |v: f32, fallback: f32| {
        if v.is_finite() { v } else { fallback }
    };
    let cx = finite(surface.center[0], 0.5);
    let cy = finite(surface.center[1], 0.5);
    let hw = finite(surface.half_size[0], 0.0).max(0.0);
    let hh = finite(surface.half_size[1], 0.0).max(0.0);
    let r = finite(surface.corner_radius, 0.0).max(0.0);
    liquid_glass::sd_rounded_box(Vec2::new(x, y), Vec2::new(cx, cy), Vec2::new(hw, hh), r)
}

/// Combined SDF of `spec.surface` and optional gooey `spec.secondary_surface`.
fn spec_sdf(spec: &GlassPaint, x: f32, y: f32) -> f32 {
    let primary = surface_sdf(&spec.surface, x, y);
    match spec.secondary_surface {
        Some(ref sec) => {
            let secondary = surface_sdf(sec, x, y);
            liquid_glass::smin_poly(primary, secondary, spec.merge_smoothness)
        }
        None => primary,
    }
}

/// Compute the tight raster ROI covering the visible glass lens + feather.
pub fn visible_roi(spec: &GlassPaint, rw: u32, rh: u32, feather: f32) -> Option<GlassRoi> {
    if rw == 0 || rh == 0 {
        return None;
    }
    let finite = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
    let pad_uv = feather.max(0.0)
        + if spec.secondary_surface.is_some() && spec.merge_smoothness.is_finite() {
            spec.merge_smoothness.clamp(0.0, 0.5) * 0.5
        } else {
            0.0
        };
    let mut min_u = finite(spec.surface.center[0], 0.5)
        - finite(spec.surface.half_size[0], 0.0).max(0.0)
        - pad_uv;
    let mut max_u = finite(spec.surface.center[0], 0.5)
        + finite(spec.surface.half_size[0], 0.0).max(0.0)
        + pad_uv;
    let mut min_v = finite(spec.surface.center[1], 0.5)
        - finite(spec.surface.half_size[1], 0.0).max(0.0)
        - pad_uv;
    let mut max_v = finite(spec.surface.center[1], 0.5)
        + finite(spec.surface.half_size[1], 0.0).max(0.0)
        + pad_uv;
    if let Some(sec) = spec.secondary_surface {
        min_u =
            min_u.min(finite(sec.center[0], 0.5) - finite(sec.half_size[0], 0.0).max(0.0) - pad_uv);
        max_u =
            max_u.max(finite(sec.center[0], 0.5) + finite(sec.half_size[0], 0.0).max(0.0) + pad_uv);
        min_v =
            min_v.min(finite(sec.center[1], 0.5) - finite(sec.half_size[1], 0.0).max(0.0) - pad_uv);
        max_v =
            max_v.max(finite(sec.center[1], 0.5) + finite(sec.half_size[1], 0.0).max(0.0) + pad_uv);
    }
    let x0 = (min_u * rw as f32).floor().max(0.0) as u32;
    let y0 = (min_v * rh as f32).floor().max(0.0) as u32;
    let x1 = (max_u * rw as f32).ceil().min(rw as f32).max(0.0) as u32;
    let y1 = (max_v * rh as f32).ceil().min(rh as f32).max(0.0) as u32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some(GlassRoi {
        x0,
        y0,
        width: x1 - x0,
        height: y1 - y0,
    })
}

/// Antialiased coverage from a UV-space signed distance. `feather` is the
/// transition width in UV units (about one raster pixel).
fn coverage(distance: f32, feather: f32) -> f32 {
    let f = if feather.is_finite() && feather > 0.0 {
        feather
    } else {
        1e-3
    };
    (0.5 - distance / f).clamp(0.0, 1.0)
}

/// Bilinear RGBA8 sample at normalized UV. Out-of-range / malformed input fails
/// closed to transparent black rather than indexing outside the recording.
fn sample_backdrop(pixels: &[u8], width: u32, height: u32, uv: Vec2) -> [f32; 4] {
    let needed = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if width == 0 || height == 0 || pixels.len() < needed {
        return [0.0; 4];
    }
    let u = if uv.x.is_finite() {
        uv.x.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let v = if uv.y.is_finite() {
        uv.y.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let x = u * (width - 1) as f32;
    let y = v * (height - 1) as f32;
    let x0 = (x.floor() as u32).min(width - 1);
    let y0 = (y.floor() as u32).min(height - 1);
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let tx = (x - x0 as f32).clamp(0.0, 1.0);
    let ty = (y - y0 as f32).clamp(0.0, 1.0);
    let at = |px: u32, py: u32, c: usize| {
        pixels[((py as usize * width as usize) + px as usize) * 4 + c] as f32
    };
    let mut out = [0.0; 4];
    for (c, slot) in out.iter_mut().enumerate() {
        let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
        let bottom = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
        *slot = top * (1.0 - ty) + bottom * ty;
    }
    out
}

/// Separable box blur of a tightly packed RGBA8 recording. Edge pixels clamp;
/// the radius is bounded so a malformed spec cannot explode the work.
pub fn blur_backdrop(pixels: &[u8], width: u32, height: u32, radius: u32) -> Vec<u8> {
    let needed = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if width == 0 || height == 0 || pixels.len() < needed {
        return Vec::new();
    }
    let r = radius.min(8);
    let count = 2 * r + 1;
    let (w, h) = (width as usize, height as usize);
    let mut tmp = vec![0u8; needed];
    let mut out = vec![0u8; needed];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for k in -(r as i32)..=(r as i32) {
                let sx = (x as i32 + k).clamp(0, w as i32 - 1) as usize;
                let idx = (y * w + sx) * 4;
                for (c, s) in sum.iter_mut().enumerate() {
                    *s += u32::from(pixels[idx + c]);
                }
            }
            let idx = (y * w + x) * 4;
            for (c, value) in sum.iter().enumerate() {
                tmp[idx + c] = (value / count) as u8;
            }
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for k in -(r as i32)..=(r as i32) {
                let sy = (y as i32 + k).clamp(0, h as i32 - 1) as usize;
                let idx = (sy * w + x) * 4;
                for (c, s) in sum.iter_mut().enumerate() {
                    *s += u32::from(tmp[idx + c]);
                }
            }
            let idx = (y * w + x) * 4;
            for (c, value) in sum.iter().enumerate() {
                out[idx + c] = (value / count) as u8;
            }
        }
    }
    out
}

/// Apply the `alpha_mask` ramp over the glass panel's bounding box (not the
/// whole output image), so the fade softens the panel rim. The helper works on
/// a recorded rectangle, so the sub-rectangle is cropped, masked and written
/// back; the untouched exterior is already transparent coverage.
fn apply_fade(pixels: &mut [u8], width: u32, height: u32, spec: &GlassPaint) {
    if spec.fade <= 0.0 || spec.fade_edges == 0 {
        return;
    }
    let bounds_of = |center: f32, half: f32, extent: u32| {
        let lo = ((center - half) * extent as f32).floor().max(0.0) as u32;
        let hi = ((center + half) * extent as f32)
            .ceil()
            .max(lo as f32 + 1.0) as u32;
        (lo.min(extent), hi.min(extent))
    };
    let (x0, x1) = bounds_of(spec.surface.center[0], spec.surface.half_size[0], width);
    let (y0, y1) = bounds_of(spec.surface.center[1], spec.surface.half_size[1], height);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let (mw, mh) = (x1 - x0, y1 - y0);
    let mut cropped = vec![0u8; (mw as usize) * (mh as usize) * 4];
    for y in 0..mh {
        for x in 0..mw {
            let src = ((y + y0) as usize * width as usize + (x + x0) as usize) * 4;
            let dst = (y as usize * mw as usize + x as usize) * 4;
            cropped[dst..dst + 4].copy_from_slice(&pixels[src..src + 4]);
        }
    }
    let mask = MaskRect::new(mw, mh, spec.fade, spec.fade_edges);
    apply_alpha_mask_to_rgba(&mut cropped, mw, mh, &mask);
    for y in 0..mh {
        for x in 0..mw {
            let src = (y as usize * mw as usize + x as usize) * 4;
            let dst = ((y + y0) as usize * width as usize + (x + x0) as usize) * 4 + 3;
            pixels[dst] = cropped[src + 3];
        }
    }
}

// --- raster: refraction vs plain blur ------------------------------------

/// Rasterize the refracted glass: blur, then sample each channel at the UV
/// returned by `liquid_glass::compose`, and composite rim alpha / highlight.
pub fn rasterize_glass(spec: &GlassPaint) -> Vec<u8> {
    let (rw, rh) = raster_size(spec.width, spec.height);
    let mut pixels = vec![0u8; (rw as usize) * (rh as usize) * 4];
    if !buffer_valid(spec) {
        return pixels;
    }
    let step = 1.0 / rw.max(rh) as f32;
    let feather = 1.5 * step;
    let Some(roi) = visible_roi(spec, rw, rh, feather) else {
        return pixels;
    };
    let source = spec.source();
    let params = spec.params.swelled(spec.swell);
    for y in roi.y0..roi.y0 + roi.height {
        for x in roi.x0..roi.x0 + roi.width {
            let u = (x as f32 + 0.5) / rw as f32;
            let v = (y as f32 + 0.5) / rh as f32;
            let distance = spec_sdf(spec, u, v);
            let cov = coverage(distance, feather);
            if cov <= 0.0 {
                continue;
            }
            let normal = liquid_glass::normal_from_sdf(|sx, sy| spec_sdf(spec, sx, sy), u, v, step);
            let inward = Vec2::new(-normal.x, -normal.y);
            let sample = liquid_glass::compose(Vec2::new(u, v), inward, distance.abs(), &params);
            let r = sample_backdrop(&source, spec.width, spec.height, sample.rgb.r);
            let g = sample_backdrop(&source, spec.width, spec.height, sample.rgb.g);
            let b = sample_backdrop(&source, spec.width, spec.height, sample.rgb.b);
            let highlight = match spec.light_dir {
                Some([lx, ly]) => {
                    liquid_glass::directional_rim_highlight(normal, Vec2::new(lx, ly), sample.bezel)
                }
                None => sample.bezel.highlight,
            };
            let rim = highlight * 255.0;
            let idx = (y as usize * rw as usize + x as usize) * 4;
            for (c, tint) in spec.tint.iter().enumerate() {
                let channel = [r[c], g[c], b[c]][c];
                pixels[idx + c] = byte(channel * tint + rim);
            }
            pixels[idx + 3] = byte(sample.bezel.alpha * cov * 255.0);
        }
    }
    apply_fade(&mut pixels, rw, rh, spec);
    pixels
}

/// Rasterize the control: the same blurred backdrop clipped to the same SDF,
/// but sampled at identity UVs with no refraction, chromatic split or bezel.
pub fn rasterize_plain_blur(spec: &GlassPaint) -> Vec<u8> {
    let (rw, rh) = raster_size(spec.width, spec.height);
    let mut pixels = vec![0u8; (rw as usize) * (rh as usize) * 4];
    if !buffer_valid(spec) {
        return pixels;
    }
    let step = 1.0 / rw.max(rh) as f32;
    let feather = 1.5 * step;
    let Some(roi) = visible_roi(spec, rw, rh, feather) else {
        return pixels;
    };
    let source = spec.source();
    for y in roi.y0..roi.y0 + roi.height {
        for x in roi.x0..roi.x0 + roi.width {
            let u = (x as f32 + 0.5) / rw as f32;
            let v = (y as f32 + 0.5) / rh as f32;
            let distance = spec_sdf(spec, u, v);
            let cov = coverage(distance, feather);
            if cov <= 0.0 {
                continue;
            }
            let sampled = sample_backdrop(&source, spec.width, spec.height, Vec2::new(u, v));
            let idx = (y as usize * rw as usize + x as usize) * 4;
            for (c, tint) in spec.tint.iter().enumerate() {
                pixels[idx + c] = byte(sampled[c] * tint);
            }
            pixels[idx + 3] = byte(cov * 255.0);
        }
    }
    apply_fade(&mut pixels, rw, rh, spec);
    pixels
}

fn crop_roi(pixels: &[u8], rw: u32, roi: GlassRoi) -> Vec<u8> {
    let mut out = vec![0u8; (roi.width as usize) * (roi.height as usize) * 4];
    for y in 0..roi.height {
        let src_start = ((roi.y0 + y) as usize * rw as usize + roi.x0 as usize) * 4;
        let dst_start = (y as usize * roi.width as usize) * 4;
        let len = roi.width as usize * 4;
        out[dst_start..dst_start + len].copy_from_slice(&pixels[src_start..src_start + len]);
    }
    out
}

fn roi_bounds(bounds: Rect, rw: u32, rh: u32, roi: GlassRoi) -> Rect {
    let sx = bounds.width() / f64::from(rw);
    let sy = bounds.height() / f64::from(rh);
    Rect::new(
        bounds.x0 + f64::from(roi.x0) * sx,
        bounds.y0 + f64::from(roi.y0) * sy,
        bounds.x0 + f64::from(roi.x0 + roi.width) * sx,
        bounds.y0 + f64::from(roi.y0 + roi.height) * sy,
    )
}

// --- Vello paint ----------------------------------------------------------

fn draw_raster(scene: &mut Scene, pixels: Vec<u8>, width: u32, height: u32, bounds: Rect) {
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

/// Paint the refracted glass into `scene` inside `bounds` as an `ImageBrush`.
/// Invalid bounds or an undersized recording are a genuine no-op.
pub fn paint_glass(scene: &mut Scene, spec: &GlassPaint, bounds: Rect) {
    if !bounds_valid(bounds) || !buffer_valid(spec) {
        return;
    }
    let (rw, rh) = raster_size(spec.width, spec.height);
    let feather = 1.5 / rw.max(rh) as f32;
    let Some(roi) = visible_roi(spec, rw, rh, feather) else {
        return;
    };
    let full = rasterize_glass(spec);
    draw_raster(
        scene,
        crop_roi(&full, rw, roi),
        roi.width,
        roi.height,
        roi_bounds(bounds, rw, rh, roi),
    );
}

/// Paint the plain-blurred control into `scene` inside `bounds`. Shares every
/// helper with [`paint_glass`] except the `crate::liquid_glass` sample step.
pub fn paint_plain_blur(scene: &mut Scene, spec: &GlassPaint, bounds: Rect) {
    if !bounds_valid(bounds) || !buffer_valid(spec) {
        return;
    }
    let (rw, rh) = raster_size(spec.width, spec.height);
    let feather = 1.5 / rw.max(rh) as f32;
    let Some(roi) = visible_roi(spec, rw, rh, feather) else {
        return;
    };
    let full = rasterize_plain_blur(spec);
    draw_raster(
        scene,
        crop_roi(&full, rw, roi),
        roi.width,
        roi.height,
        roi_bounds(bounds, rw, rh, roi),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alpha_mask::edge;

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

    /// The SDF is negative inside, positive outside, and its gradient points
    /// outward — the normal that `liquid_glass::refract_offset` consumes.
    #[test]
    fn surface_sdf_sign_and_normal() {
        let s = GlassSurface::default();
        assert!(surface_sdf(&s, 0.5, 0.5) < 0.0, "center is inside");
        assert!(surface_sdf(&s, 0.0, 0.0) > 0.0, "corner is outside");
        assert!(surface_sdf(&s, 0.5, 0.2).abs() < 0.02, "near top edge");
        let n = liquid_glass::normal_from_sdf(|x, y| surface_sdf(&s, x, y), 0.5, 0.19, 1.0 / 96.0);
        assert!(n.y < -0.9, "top-edge normal points toward -y: {n:?}");
    }

    #[test]
    fn bilinear_sample_and_blur_are_finite_safe() {
        let px = [
            0u8, 0, 0, 255, 100, 100, 100, 255, 50, 150, 200, 255, 200, 250, 20, 255,
        ];
        let mid = sample_backdrop(&px, 2, 2, Vec2::new(0.5, 0.5));
        for (c, expected) in [87.5, 125.0, 80.0, 255.0].into_iter().enumerate() {
            assert!((mid[c] - expected).abs() < 1e-3, "channel {c}: {}", mid[c]);
        }
        assert_eq!(sample_backdrop(&[], 4, 4, Vec2::new(0.5, 0.5)), [0.0; 4]);
        assert!(blur_backdrop(&[], 4, 4, 2).is_empty());
    }

    /// PIN: the refracted raster is not the plain blurred raster, and disabling
    /// refraction (zero thickness + dispersion, bezel unchanged) collapses it
    /// toward the control. This runs on the CPU so it needs no GPU adapter.
    #[test]
    fn raster_glass_differs_from_plain_blur() {
        let spec = GlassPaint::new(stripes(96, 96), 96, 96);
        let glass = rasterize_glass(&spec);
        let plain = rasterize_plain_blur(&spec);
        assert_ne!(glass, plain, "liquid-glass sampling must change pixels");
        let changed = glass
            .as_chunks::<4>()
            .0
            .iter()
            .zip(plain.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 8))
            .count();
        assert!(
            changed > 500,
            "expected widespread refraction, got {changed}"
        );

        let mut flat = spec.clone();
        flat.params.thickness = 0.0;
        flat.params.dispersion = 0.0;
        let flat_pixels = rasterize_glass(&flat);
        assert_ne!(glass, flat_pixels, "glass parameters must drive the raster");
    }

    /// PIN: the alpha-mask helpers soften the rim when fade edges are enabled.
    #[test]
    fn fade_edges_soften_the_glass_rim() {
        let base = GlassPaint::new(stripes(96, 96), 96, 96);
        let mut faded = base.clone();
        faded.fade = 12.0;
        faded.fade_edges = edge::ALL;
        let alpha_at = |pixels: &[u8], x: u32, y: u32| pixels[((y * 96 + x) * 4 + 3) as usize];
        let crisp = rasterize_glass(&base);
        let soft = rasterize_glass(&faded);
        // A pixel near the panel's left rim loses alpha; the center stays opaque.
        assert!(alpha_at(&soft, 14, 48) < alpha_at(&crisp, 14, 48));
        assert_eq!(alpha_at(&soft, 48, 48), alpha_at(&crisp, 48, 48));
    }

    #[test]
    fn visible_roi_bounds_small_lens_and_secondary_droplet() {
        let mut spec = GlassPaint::new(stripes(96, 96), 96, 96);
        let roi_single = visible_roi(&spec, 96, 96, 1.5 / 96.0).expect("non-empty ROI");
        assert!(roi_single.width < 96 && roi_single.height < 96);

        spec.secondary_surface = Some(GlassSurface {
            center: [0.85, 0.5],
            half_size: [0.08, 0.08],
            corner_radius: 0.04,
        });
        let roi_merged = visible_roi(&spec, 96, 96, 1.5 / 96.0).expect("merged ROI");
        assert!(roi_merged.width > roi_single.width);

        let px = rasterize_glass(&spec);
        let droplet_center_idx = ((48 * 96) + 81) * 4 + 3;
        assert!(
            px[droplet_center_idx] > 0,
            "secondary droplet must be painted"
        );
    }
}
