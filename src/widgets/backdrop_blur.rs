//! Backdrop blur helpers (REQ-273 stage 2).
//!
//! The widget renderer paints backdrop-blur panels in two passes: a capture
//! pass renders the scene without the panels, its pixels are read back, and
//! each panel's region is downsampled and blurred here on the CPU. The paint
//! pass then draws the blurred image clipped to the panel's rounded bounds.
//!
//! The blur is a separable three-pass box blur over a downsampled grid —
//! inexpensive (panels are typically ≤ 400×240 logical pixels and are
//! reduced to ≈64 pixels of detail before blurring) and visually equivalent
//! to a gaussian stack for small radii.

use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

/// Crops `pixels` (tightly packed RGBA8, `width * height` pixels) to the
/// `(left, top, right, bottom)` rectangle, clamped to the source bounds.
/// Returns `(cropped, width, height)`.
fn crop_rgba(
    pixels: &[u8],
    width: u32,
    height: u32,
    (left, top, right, bottom): (u32, u32, u32, u32),
) -> (Vec<u8>, u32, u32) {
    let left = left.min(width);
    let right = right.min(width);
    let top = top.min(height);
    let bottom = bottom.min(height);
    if right <= left || bottom <= top {
        return (Vec::new(), 0, 0);
    }
    let width_usize = width as usize;
    let stride = match width_usize.checked_mul(4) {
        Some(stride) => stride,
        None => return (Vec::new(), 0, 0),
    };
    let needed = match (height as usize).checked_mul(stride) {
        Some(needed) => needed,
        None => return (Vec::new(), 0, 0),
    };
    if pixels.len() < needed {
        return (Vec::new(), 0, 0);
    }
    let out_width = (right - left) as usize;
    let out_height = (bottom - top) as usize;
    let span = out_width * 4;
    let out_len = match out_height.checked_mul(span) {
        Some(len) => len,
        None => return (Vec::new(), 0, 0),
    };
    let mut out = vec![0u8; out_len];
    for row in 0..out_height {
        let source_row = (top as usize + row) * stride;
        let destination_row = row * span;
        let source_start = source_row + left as usize * 4;
        out[destination_row..destination_row + span]
            .copy_from_slice(&pixels[source_start..source_start + span]);
    }
    (out, right - left, bottom - top)
}

/// Averages `src` down by a factor of `factor` (nearest integer ≥ 1),
/// returning `(downsampled, downsampled_width, downsampled_height)`.
fn downsample_rgba(src: &[u8], width: u32, height: u32, factor: u32) -> (Vec<u8>, u32, u32) {
    let factor = factor.max(1);
    let width_usize = width as usize;
    let height_usize = height as usize;
    let stride = match width_usize.checked_mul(4) {
        Some(stride) => stride,
        None => return (Vec::new(), 0, 0),
    };
    let needed = match height_usize.checked_mul(stride) {
        Some(needed) => needed,
        None => return (Vec::new(), 0, 0),
    };
    if src.len() < needed {
        return (Vec::new(), 0, 0);
    }
    if factor == 1 {
        return (src.to_vec(), width, height);
    }
    let out_width = width.div_ceil(factor).max(1);
    let out_height = height.div_ceil(factor).max(1);
    let out_len = match (out_width as usize)
        .checked_mul(out_height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
    {
        Some(len) => len,
        None => return (Vec::new(), 0, 0),
    };
    let mut out = vec![0u8; out_len];
    for out_y in 0..out_height {
        for out_x in 0..out_width {
            let mut sum = [0u64; 4];
            let mut count = 0u64;
            let y0 = out_y.saturating_mul(factor);
            let y1 = y0.saturating_add(factor).min(height);
            let x0 = out_x.saturating_mul(factor);
            let x1 = x0.saturating_add(factor).min(width);
            for y in y0..y1 {
                let row = y as usize * stride;
                for x in x0..x1 {
                    let index = row + x as usize * 4;
                    for channel in 0..4 {
                        sum[channel] += u64::from(src[index + channel]);
                    }
                    count += 1;
                }
            }
            let out_index = (out_y as usize * out_width as usize + out_x as usize) * 4;
            for channel in 0..4 {
                out[out_index + channel] = (sum[channel] / count.max(1)) as u8;
            }
        }
    }
    (out, out_width, out_height)
}

/// One horizontal box-blur pass of `src` (RGBA8, `width * height` pixels),
/// window `2 * radius + 1`.
fn horizontal_blur(src: &[u8], width: u32, height: u32, radius: usize) -> Vec<u8> {
    if radius == 0 || width == 0 || height == 0 {
        return src.to_vec();
    }
    let stride = width as usize * 4;
    let mut out = vec![0u8; src.len()];
    for y in 0..height as usize {
        let row = &src[y * stride..(y + 1) * stride];
        let row_out = &mut out[y * stride..(y + 1) * stride];
        for x in 0..width as usize {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(width as usize - 1);
            let mut sum = [0usize; 4];
            for index in x0..=x1 {
                for channel in 0..4 {
                    sum[channel] += usize::from(row[index * 4 + channel]);
                }
            }
            let span = x1 - x0 + 1;
            for channel in 0..4 {
                row_out[x * 4 + channel] = (sum[channel] / span) as u8;
            }
        }
    }
    out
}

/// One vertical box-blur pass of `src` (RGBA8, `width * height` pixels),
/// window `2 * radius + 1`.
fn vertical_blur(src: &[u8], width: u32, height: u32, radius: usize) -> Vec<u8> {
    if radius == 0 || width == 0 || height == 0 {
        return src.to_vec();
    }
    let stride = width as usize * 4;
    let mut out = vec![0u8; src.len()];
    for x in 0..width as usize {
        for y in 0..height as usize {
            let y0 = y.saturating_sub(radius);
            let y1 = (y + radius).min(height as usize - 1);
            let mut sum = [0usize; 4];
            for index in y0..=y1 {
                let pixel = index * stride + x * 4;
                for channel in 0..4 {
                    sum[channel] += usize::from(src[pixel + channel]);
                }
            }
            let span = y1 - y0 + 1;
            let pixel = y * stride + x * 4;
            for channel in 0..4 {
                out[pixel + channel] = (sum[channel] / span) as u8;
            }
        }
    }
    out
}

/// Three box passes approximate a gaussian of the same standard deviation.
pub(crate) fn box_blur_rgba(pixels: &[u8], width: u32, height: u32, radius: usize) -> Vec<u8> {
    let expected = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if width == 0 || height == 0 || pixels.len() < expected {
        return pixels.to_vec();
    }
    let pass_radius = radius.max(1);
    let mut buffer = pixels.to_vec();
    for _ in 0..3 {
        buffer = horizontal_blur(&buffer, width, height, pass_radius);
        buffer = vertical_blur(&buffer, width, height, pass_radius);
    }
    buffer
}

/// Builds the blurred panel images for each bound. Adjacent panels re-blur
/// from the same capture, so the cost grows linearly with the number of
/// panels; the crop is a small sub-rect of the frame in practice.
pub(crate) fn blur_panel_regions(
    pixels: &[u8],
    width: u32,
    height: u32,
    panels: &[crate::widgets::BackdropBlurBounds],
    scale: f32,
) -> Vec<(crate::view::ViewId, ImageData)> {
    if !scale.is_finite()
        || scale <= 0.0
        || width == 0
        || height == 0
        || crate::system_appearance::prefers_reduced_transparency()
    {
        return Vec::new();
    }
    let needed = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4));
    if needed.is_none_or(|needed| pixels.len() < needed) {
        return Vec::new();
    }
    let mut images = Vec::with_capacity(panels.len());
    let scale64 = f64::from(scale);
    let max_w = f64::from(width);
    let max_h = f64::from(height);
    for panel in panels {
        if !panel.x.is_finite()
            || !panel.y.is_finite()
            || !panel.width.is_finite()
            || !panel.height.is_finite()
            || panel.width <= 0.0
            || panel.height <= 0.0
        {
            continue;
        }
        let left = (f64::from(panel.x) * scale64).floor().clamp(0.0, max_w) as u32;
        let top = (f64::from(panel.y) * scale64).floor().clamp(0.0, max_h) as u32;
        let right = ((f64::from(panel.x) + f64::from(panel.width)) * scale64)
            .ceil()
            .clamp(0.0, max_w) as u32;
        let bottom = ((f64::from(panel.y) + f64::from(panel.height)) * scale64)
            .ceil()
            .clamp(0.0, max_h) as u32;
        let (crop, crop_width, crop_height) =
            crop_rgba(pixels, width, height, (left, top, right, bottom));
        if crop.is_empty() {
            continue;
        }
        // Downsample to ≈ 64 logical pixels on the long edge (bounded blur cost).
        let downsample = crop_width.max(crop_height).div_ceil(64).max(1);
        let (small, small_width, small_height) =
            downsample_rgba(&crop, crop_width, crop_height, downsample);
        // Three box passes at ~ radius/6 of the downsampled resolution.
        let radius = ((f64::from(panel.radius) / f64::from(downsample)).round() as usize).max(1);
        let passes = plan_panel_blur_passes(small_width, small_height, 2, radius as f32);
        let pass_radius = passes
            .first()
            .map(|s| s.offset_px.round() as usize)
            .unwrap_or(radius)
            .max(1);
        let blurred = box_blur_rgba(&small, small_width, small_height, pass_radius);
        images.push((
            panel.id,
            ImageData {
                data: Blob::new(std::sync::Arc::new(blurred.into_boxed_slice())),
                format: ImageFormat::Rgba8,
                alpha_type: ImageAlphaType::Alpha,
                width: small_width,
                height: small_height,
            },
        ));
    }
    images
}

/// Keeps Vello's persistent image atlas alive while rendering a capture scene.
///
/// Vello's resolver takes a `resolve_solid_paths_only` fast path when a scene
/// has no draw patches. That path returns a zero-sized `Images` descriptor, so
/// `render_to_texture` frees and recreates the renderer's persistent image-atlas
/// texture at 1×1. The resolver's CPU cache still marks the frame's text
/// `ImageData` as resident and clean, so the next main pass never re-uploads
/// them: every glyph goes blank while vector shapes (cards, borders, icon
/// strokes) keep painting — exactly the native backdrop-blur symptom.
///
/// A capture scene can be patch-free when the whole subtree (including all
/// text) lives inside the skipped blur panel. Drawing a harmless 1×1 fully
/// transparent image guarantees a non-empty patch stream, so the atlas proxy
/// keeps its size and the cached glyph images stay resident across passes.
pub(crate) fn preserve_image_atlas(scene: &mut vello::Scene) {
    use vello::peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat};
    static KEEPALIVE: std::sync::OnceLock<ImageData> = std::sync::OnceLock::new();
    let image = KEEPALIVE.get_or_init(|| ImageData {
        data: Blob::new(std::sync::Arc::new(vec![0u8; 4].into_boxed_slice())),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width: 1,
        height: 1,
    });
    // Far outside the viewport and fully transparent: never visible, but it
    // still registers an image patch so the atlas is preserved.
    scene.draw_image(
        &ImageBrush::new(image.clone()),
        vello::kurbo::Affine::translate((-1024.0, -1024.0)),
    );
}

/// Plans a Dual-Kawase downsample + upsample pyramid for a backdrop-blur panel.
pub(crate) fn plan_panel_blur_passes(
    width: u32,
    height: u32,
    iterations: u32,
    offset_px: f32,
) -> Vec<crate::compute_fx::BlurPassStep> {
    crate::compute_fx::plan_dual_kawase_passes(width, height, iterations, offset_px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_blur_and_panel_regions_handle_zero_and_non_finite_inputs() {
        assert!(box_blur_rgba(&[], 0, 0, 4).is_empty());
        assert!(blur_panel_regions(&[], 0, 0, &[], 1.0).is_empty());
        assert!(blur_panel_regions(&[0u8; 4], 1, 1, &[], f32::NAN).is_empty());
    }

    #[test]
    fn dual_kawase_pass_planner_builds_symmetric_pyramid() {
        let steps = plan_panel_blur_passes(400, 240, 2, 1.5);
        assert_eq!(steps.len(), 4);
        assert_eq!(
            steps[0].direction,
            crate::compute_fx::BlurPassDirection::Downsample
        );
        assert_eq!(steps[0].dst_size, [200, 120]);
        assert_eq!(
            steps[3].direction,
            crate::compute_fx::BlurPassDirection::Upsample
        );
        assert_eq!(steps[3].dst_size, [400, 240]);
    }
}

#[cfg(test)]
mod safety_tests {
    use super::*;

    #[test]
    fn box_blur_rgba_rejects_short_buffer_and_empty_panel() {
        assert_eq!(box_blur_rgba(&[1, 2, 3], 4, 4, 2), vec![1, 2, 3]);
        let panel = crate::widgets::BackdropBlurBounds {
            id: crate::view::ViewId(1),
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 10.0,
            radius: 4,
        };
        assert!(blur_panel_regions(&[0; 16], 2, 2, &[panel], 1.0).is_empty());
    }

    #[test]
    fn crop_and_downsample_reject_short_buffers_without_panicking() {
        assert_eq!(crop_rgba(&[0; 8], 4, 4, (0, 0, 4, 4)), (Vec::new(), 0, 0));
        assert_eq!(downsample_rgba(&[0; 8], 4, 4, 2), (Vec::new(), 0, 0));
        assert_eq!(crop_rgba(&[0; 64], 4, 4, (2, 2, 4, 4)).1, 2);
    }

    #[test]
    fn blur_panel_regions_rejects_short_frame_and_clamps_out_of_bounds_panels() {
        let panel = crate::widgets::BackdropBlurBounds {
            id: crate::view::ViewId(1),
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
            radius: 4,
        };
        // 4x4 RGBA needs 64 bytes; a short frame must produce no panics or images.
        assert!(blur_panel_regions(&[0; 16], 4, 4, &[panel.clone()], 1.0).is_empty());

        // A panel far outside the frame clamps to an empty crop.
        let far = crate::widgets::BackdropBlurBounds {
            id: crate::view::ViewId(2),
            x: 1.0e30,
            y: 1.0e30,
            width: 4.0,
            height: 4.0,
            radius: 4,
        };
        let frame = vec![255u8; 4 * 4 * 4];
        assert!(blur_panel_regions(&frame, 4, 4, &[far], 1.0).is_empty());

        // A fully in-bounds panel still produces one image.
        let images = blur_panel_regions(&frame, 4, 4, &[panel], 1.0);
        assert_eq!(images.len(), 1);
        let (_, image) = &images[0];
        assert!(image.width > 0 && image.height > 0);
    }
}
