//! Safe, bounded SVG rasterization for the retained Vello image pipeline.

use std::sync::Arc;

use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

use crate::image::ImageCache;
use crate::view::ImageFit;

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
        // REQ-500: both limits are checked before any pixmap is allocated.
        crate::cap_policy::validate_svg_dimensions(width, height)?;
        crate::cap_policy::validate_svg_source_len(source.len())?;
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

    /// REQ-500 pin: an oversized raster request must be diagnosed before a
    /// pixmap is allocated. Removing the cap makes `rasterize` succeed (or
    /// attempt a huge allocation) and this test fails at the `expect` call.
    #[test]
    fn oversized_raster_dimensions_are_diagnosed_without_allocating() {
        let mut rasterizer = SvgRasterizer::default();

        let over_side = rasterizer
            .rasterize(
                SVG,
                crate::cap_policy::MAX_SVG_DIMENSION + 1,
                1,
                ImageFit::Fill,
            )
            .err()
            .expect("dimension cap must reject an oversized side");
        assert!(
            over_side.contains(&crate::cap_policy::MAX_SVG_DIMENSION.to_string()),
            "{over_side}"
        );

        let over_area = rasterizer
            .rasterize(SVG, 5_000, 5_000, ImageFit::Fill)
            .err()
            .expect("pixel-area cap must reject an oversized raster");
        assert!(over_area.contains("pixel"), "{over_area}");

        assert_eq!(
            rasterizer.cache_stats().0,
            0,
            "rejected rasters must never enter the image cache"
        );
    }
}
