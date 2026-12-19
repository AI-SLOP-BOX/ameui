//! CPU reference for text decoration (gradient / stroke / shadow).
//!
//! Real frames with a wgpu device use `core::text_decoration_gpu` instead;
//! this path is the pure fallback for headless and no-adapter hosts.

use crate::text_style::{
    GradientFill, GradientGeometry, gradient_rgb, outline_radius, shadow_pixel_offset,
};

pub(crate) struct CpuDecorationArgs<'a> {
    pub(crate) pixels: &'a mut [u8],
    pub(crate) ink: &'a [(usize, u8, u32, u32)],
    pub(crate) raster_width: u32,
    pub(crate) raster_height: u32,
    pub(crate) font_size: f32,
    pub(crate) scale_factor: f32,
    pub(crate) gradient: Option<&'a GradientFill>,
    pub(crate) stroke: Option<crate::text_style::StrokeStyle>,
    pub(crate) shadow: Option<crate::text_style::ShadowStyle>,
}

pub(crate) fn apply(args: CpuDecorationArgs<'_>) {
    let CpuDecorationArgs {
        pixels,
        ink,
        raster_width,
        raster_height,
        font_size,
        scale_factor,
        gradient,
        stroke,
        shadow,
    } = args;
    // Drop shadow: offset ink copies behind the fill; the offset is bounded
    // by the stroke helper so the shadow never detaches from its glyph.
    if let Some(shadow) = shadow {
        let (dx, dy) = shadow_pixel_offset(shadow, font_size, scale_factor);
        for &(_, coverage, x, y) in ink {
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= raster_width as i32 || ny >= raster_height as i32 {
                continue;
            }
            let target = ((ny as u32 * raster_width + nx as u32) * 4) as usize;
            let alpha = ((shadow.color[3] as u16 * coverage as u16) / 255) as u8;
            if alpha > pixels[target + 3] {
                let c = shadow.color;
                pixels[target..target + 4].copy_from_slice(&[c[0], c[1], c[2], alpha]);
            }
        }
    }
    // Stroke: dilate coverage into a bounded outline. Fill pixels keep
    // their color (coverage alpha >= stroke alpha); neighbours change.
    if let Some(stroke) = stroke {
        let radius = outline_radius(stroke, font_size, scale_factor);
        for &(_, coverage, x, y) in ink {
            for sy in -radius..=radius {
                for sx in -radius..=radius {
                    let nx = x as i32 + sx;
                    let ny = y as i32 + sy;
                    if nx < 0 || ny < 0 || nx >= raster_width as i32 || ny >= raster_height as i32 {
                        continue;
                    }
                    let target = ((ny as u32 * raster_width + nx as u32) * 4) as usize;
                    let alpha = ((stroke.color[3] as u16 * coverage as u16) / 255) as u8;
                    if alpha > pixels[target + 3] {
                        let c = stroke.color;
                        pixels[target..target + 4].copy_from_slice(&[c[0], c[1], c[2], alpha]);
                    }
                }
            }
        }
    }
    // Gradient fill: a linear gradient uses the glyph ink box so the
    // left/right glyph pixels hit the exact end stops; radial uses distance
    // from the raster centre instead.
    if let Some(gradient) = gradient {
        let (min_x, max_x) = ink
            .iter()
            .map(|&(_, _, x, _)| x)
            .fold((u32::MAX, 0u32), |(lo, hi), x| (lo.min(x), hi.max(x)));
        let span = (max_x.saturating_sub(min_x)).max(1) as f32;
        let center_x = raster_width as f32 * 0.5;
        let center_y = raster_height as f32 * 0.5;
        let radial_max = (raster_width as f32 * 0.5).max(1.0);
        for &(offset, coverage, x, y) in ink {
            let t = match gradient.geometry {
                GradientGeometry::Linear => (x as f32 - min_x as f32) / span,
                GradientGeometry::Radial => {
                    let dx = x as f32 - center_x;
                    let dy = y as f32 - center_y;
                    (dx * dx + dy * dy).sqrt() / radial_max
                }
            };
            let [r, g, b] = gradient_rgb(&gradient.stops, t);
            if coverage >= pixels[offset + 3] {
                pixels[offset..offset + 4].copy_from_slice(&[r, g, b, coverage]);
            }
        }
    }
}
