//! Safe, bounded SVG rasterization for the retained Vello image pipeline.

use std::sync::Arc;

use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

use crate::image::ImageCache;
use crate::view::ImageFit;

const MAX_SOURCE_BYTES: usize = 4 * 1024 * 1024;
const MAX_DIMENSION: u32 = 4096;
const MAX_PIXELS: u64 = 16 * 1024 * 1024;

/// Rasterizes SVG documents into shareable Vello image resources.
///
/// This first implementation intentionally accepts SVG markup only. External file
/// references are disabled; embedded `data:` images are handled by usvg/resvg.
pub struct SvgRasterizer {
    cache: ImageCache<(u64, u32, u32, ImageFit)>,
    fontdb: Arc<resvg::usvg::fontdb::Database>,
}

impl Default for SvgRasterizer {
    fn default() -> Self {
        let mut fontdb = resvg::usvg::fontdb::Database::new();
        fontdb.load_system_fonts();
        Self {
            cache: ImageCache::default(),
            fontdb: Arc::new(fontdb),
        }
    }
}

impl SvgRasterizer {
    pub(crate) fn cache_stats(&self) -> (usize, usize) {
        self.cache.stats()
    }

    pub fn rasterize(
        &mut self,
        source: &str,
        width: u32,
        height: u32,
        fit: ImageFit,
    ) -> Result<ImageData, String> {
        validate_dimensions(width, height)?;
        if source.len() > MAX_SOURCE_BYTES {
            return Err("SVG source exceeds the 4 MiB limit".to_owned());
        }
        let key = (crate::image::source_fingerprint(source), width, height, fit);
        if let Some(image) = self.cache.get_source(&key, source) {
            return Ok(image);
        }

        let options = resvg::usvg::Options {
            // Keep SVG text aligned with Ame's platform default instead of
            // forcing a macOS-only family on Windows, Linux, or Android.
            font_family: crate::widgets::DEFAULT_UI_FONT_FAMILY.to_owned(),
            fontdb: self.fontdb.clone(),
            image_href_resolver: resvg::usvg::ImageHrefResolver {
                resolve_data: resvg::usvg::ImageHrefResolver::default_data_resolver(),
                resolve_string: Box::new(|_, _| None),
            },
            ..Default::default()
        };
        let tree = resvg::usvg::Tree::from_str(source, &options)
            .map_err(|error| format!("invalid SVG: {error:?}"))?;
        let size = tree.size();
        if !size.width().is_finite()
            || !size.height().is_finite()
            || size.width() <= 0.0
            || size.height() <= 0.0
        {
            return Err("SVG logical dimensions must be finite and greater than zero".to_owned());
        }
        let sx = width as f32 / size.width();
        let sy = height as f32 / size.height();
        let transform = match fit {
            ImageFit::Contain => {
                let scale = sx.min(sy);
                let x = (width as f32 - size.width() * scale) / 2.0;
                let y = (height as f32 - size.height() * scale) / 2.0;
                resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(x, y)
            }
            ImageFit::Cover => {
                let scale = sx.max(sy);
                let x = (width as f32 - size.width() * scale) / 2.0;
                let y = (height as f32 - size.height() * scale) / 2.0;
                resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(x, y)
            }
            ImageFit::Fill => resvg::tiny_skia::Transform::from_scale(sx, sy),
        };
        let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
            .ok_or_else(|| "unable to allocate SVG raster buffer".to_owned())?;
        resvg::render(&tree, transform, &mut pixmap.as_mut());

        let image = ImageData {
            data: Blob::new(Arc::new(pixmap.data().to_vec())),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::AlphaPremultiplied,
            width,
            height,
        };
        let cache_bytes = pixel_bytes(width, height)?.saturating_add(source.len());
        self.cache
            .insert_source(key, Arc::from(source), image.clone(), cache_bytes);
        Ok(image)
    }
}

fn validate_dimensions(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(format!(
            "SVG raster dimensions must be between 1 and {MAX_DIMENSION} pixels"
        ));
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err("SVG raster exceeds the 16 megapixel limit".to_owned());
    }
    Ok(())
}

fn pixel_bytes(width: u32, height: u32) -> Result<usize, String> {
    width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .and_then(|bytes| usize::try_from(bytes).ok())
        .ok_or_else(|| "SVG raster byte size overflow".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 2 1"><rect width="2" height="1" fill="#ff0000"/></svg>"##;

    #[test]
    fn fit_modes_preserve_aspect_ratio_or_fill_the_svg_frame() {
        let mut rasterizer = SvgRasterizer::default();
        let contain = rasterizer.rasterize(SVG, 4, 4, ImageFit::Contain).unwrap();
        let cover = rasterizer.rasterize(SVG, 4, 4, ImageFit::Cover).unwrap();
        let fill = rasterizer.rasterize(SVG, 4, 4, ImageFit::Fill).unwrap();

        let contain_pixels = contain.data.as_ref();
        let cover_pixels = cover.data.as_ref();
        let fill_pixels = fill.data.as_ref();
        assert_eq!(contain_pixels[3], 0, "contain leaves transparent letterbox");
        assert_eq!(cover_pixels[3], 255, "cover crops to the frame edges");
        assert_eq!(fill_pixels[3], 255, "fill stretches across the frame");
        assert_ne!(
            contain_pixels, cover_pixels,
            "fit mode is part of the cache key"
        );
    }
}
