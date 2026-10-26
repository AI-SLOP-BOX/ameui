//! Bounded decoding for embedded raster images used by the retained Vello renderer.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

use base64::Engine as _;
use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

use crate::view::ImageFit;

// A 4 MiB host asset expands to at most 5,592,408 base64 bytes plus its URI prefix.
const MAX_SOURCE_BYTES: usize = 5_592_450;
const MAX_DIMENSION: u32 = 4096;
const MAX_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = 32;

struct CacheEntry {
    image: ImageData,
    source: Option<Arc<str>>,
    bytes: usize,
    last_used: u64,
}

/// Byte-bounded LRU shared by decoded raster and SVG resources. Accounting
/// includes the decoded pixel buffer and the retained source-key bytes.
pub(crate) struct ImageCache<K> {
    entries: HashMap<K, CacheEntry>,
    bytes: usize,
    clock: u64,
}

impl<K> Default for ImageCache<K> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            clock: 0,
        }
    }
}

impl<K: Clone + Eq + Hash> ImageCache<K> {
    pub(crate) fn stats(&self) -> (usize, usize) {
        (self.entries.len(), self.bytes)
    }

    #[cfg(test)]
    pub(crate) fn get(&mut self, key: &K) -> Option<ImageData> {
        self.clock = self.clock.saturating_add(1);
        let entry = self.entries.get_mut(key)?;
        entry.last_used = self.clock;
        Some(entry.image.clone())
    }

    #[cfg(test)]
    pub(crate) fn insert(&mut self, key: K, image: ImageData, bytes: usize) {
        self.insert_inner(key, None, image, bytes);
    }

    pub(crate) fn get_source(&mut self, key: &K, source: &str) -> Option<ImageData> {
        self.clock = self.clock.saturating_add(1);
        let entry = self.entries.get_mut(key)?;
        if entry.source.as_deref() != Some(source) {
            return None;
        }
        entry.last_used = self.clock;
        Some(entry.image.clone())
    }

    pub(crate) fn insert_source(
        &mut self,
        key: K,
        source: Arc<str>,
        image: ImageData,
        bytes: usize,
    ) {
        self.insert_inner(key, Some(source), image, bytes);
    }

    fn insert_inner(&mut self, key: K, source: Option<Arc<str>>, image: ImageData, bytes: usize) {
        if bytes > MAX_CACHE_BYTES {
            return;
        }
        if let Some(previous) = self.entries.remove(&key) {
            self.bytes = self.bytes.saturating_sub(previous.bytes);
        }
        while self.entries.len() >= MAX_CACHE_ENTRIES
            || self.bytes.saturating_add(bytes) > MAX_CACHE_BYTES
        {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| key.clone());
            let Some(oldest) = oldest else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(removed.bytes);
            }
        }
        self.clock = self.clock.saturating_add(1);
        self.bytes = self.bytes.saturating_add(bytes);
        self.entries.insert(
            key,
            CacheEntry {
                image,
                source,
                bytes,
                last_used: self.clock,
            },
        );
    }
}

/// Decodes bounded `data:image/...;base64,...` sources into shareable Vello images.
///
/// PNG, JPEG, and WebP are supported. Network URLs and filesystem paths are not
/// loaded by the renderer; callers can load them themselves and pass data URIs.
#[derive(Default)]
pub struct ImageDecoder {
    cache: ImageCache<(u64, u32, u32, ImageFit)>,
}

impl ImageDecoder {
    pub(crate) fn cache_stats(&self) -> (usize, usize) {
        self.cache.stats()
    }

    pub fn decode(
        &mut self,
        source: &str,
        width: u32,
        height: u32,
        fit: ImageFit,
    ) -> Result<ImageData, String> {
        validate_dimensions(width, height)?;
        if source.len() > MAX_SOURCE_BYTES {
            return Err("image data URI exceeds the 4 MiB decoded-source limit".to_owned());
        }
        let key = (source_fingerprint(source), width, height, fit);
        if let Some(image) = self.cache.get_source(&key, source) {
            return Ok(image);
        }

        let (mime, payload) = source
            .strip_prefix("data:image/")
            .and_then(|value| value.split_once(";base64,"))
            .ok_or_else(|| "image source must be a base64 data URI".to_owned())?;
        let format = match mime.to_ascii_lowercase().as_str() {
            "png" => image::ImageFormat::Png,
            "jpeg" | "jpg" => image::ImageFormat::Jpeg,
            "webp" => image::ImageFormat::WebP,
            _ => return Err(format!("unsupported image MIME type: image/{mime}")),
        };
        let encoded = base64::engine::general_purpose::STANDARD
            .decode(payload)
            .map_err(|error| format!("invalid base64 image data: {error}"))?;
        let max_encoded = usize::try_from(MAX_PIXELS)
            .unwrap_or(usize::MAX)
            .saturating_mul(4);
        if encoded.len() > max_encoded {
            return Err("encoded image exceeds the 64 MiB decode limit".to_owned());
        }
        let decoded = image::load_from_memory_with_format(&encoded, format)
            .map_err(|error| format!("invalid image data: {error}"))?;
        if decoded.width() > MAX_DIMENSION
            || decoded.height() > MAX_DIMENSION
            || u64::from(decoded.width()) * u64::from(decoded.height()) > MAX_PIXELS
        {
            return Err("source image exceeds the 4096 pixel / 16 megapixel limit".to_owned());
        }
        let source_width = decoded.width();
        let source_height = decoded.height();
        let source_ratio = source_width as f64 / source_height as f64;
        let target_ratio = width as f64 / height as f64;
        let canvas = match fit {
            ImageFit::Contain => {
                let scale =
                    (width as f64 / source_width as f64).min(height as f64 / source_height as f64);
                let fitted_width = (source_width as f64 * scale)
                    .round()
                    .clamp(1.0, width as f64) as u32;
                let fitted_height = (source_height as f64 * scale)
                    .round()
                    .clamp(1.0, height as f64) as u32;
                let fitted = decoded.resize_exact(
                    fitted_width,
                    fitted_height,
                    image::imageops::FilterType::Lanczos3,
                );
                let mut canvas = image::RgbaImage::new(width, height);
                image::imageops::overlay(
                    &mut canvas,
                    &fitted.into_rgba8(),
                    i64::from((width - fitted_width) / 2),
                    i64::from((height - fitted_height) / 2),
                );
                canvas
            }
            ImageFit::Cover => {
                let crop = if source_ratio > target_ratio {
                    let crop_width = (source_height as f64 * target_ratio)
                        .round()
                        .clamp(1.0, source_width as f64)
                        as u32;
                    decoded.crop_imm(
                        (source_width - crop_width) / 2,
                        0,
                        crop_width,
                        source_height,
                    )
                } else {
                    let crop_height = (source_width as f64 / target_ratio)
                        .round()
                        .clamp(1.0, source_height as f64)
                        as u32;
                    decoded.crop_imm(
                        0,
                        (source_height - crop_height) / 2,
                        source_width,
                        crop_height,
                    )
                };
                crop.resize_exact(width, height, image::imageops::FilterType::Lanczos3)
                    .into_rgba8()
            }
            ImageFit::Fill => decoded
                .resize_exact(width, height, image::imageops::FilterType::Lanczos3)
                .into_rgba8(),
        };
        let rgba = canvas.into_raw();
        let data = ImageData {
            data: Blob::new(Arc::new(rgba)),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width,
            height,
        };
        let cache_bytes = pixel_bytes(width, height)?.saturating_add(source.len());
        self.cache
            .insert_source(key, Arc::from(source), data.clone(), cache_bytes);
        Ok(data)
    }
}

pub(crate) fn source_fingerprint(source: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    hasher.finish()
}

fn validate_dimensions(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(format!(
            "image dimensions must be between 1 and {MAX_DIMENSION} pixels"
        ));
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err("image output exceeds the 16 megapixel limit".to_owned());
    }
    Ok(())
}

fn pixel_bytes(width: u32, height: u32) -> Result<usize, String> {
    width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .and_then(|bytes| usize::try_from(bytes).ok())
        .ok_or_else(|| "image byte size overflow".to_owned())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn gradient_png_uri() -> String {
        let source = image::RgbaImage::from_fn(4, 2, |x, _| match x {
            0 => image::Rgba([0, 0, 255, 255]),
            1 => image::Rgba([0, 255, 0, 255]),
            2 => image::Rgba([255, 0, 0, 255]),
            _ => image::Rgba([255, 255, 0, 255]),
        });
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(source)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes.into_inner())
        )
    }

    #[test]
    fn contain_letterboxes_cover_center_crops_and_fill_stretches() {
        let source = gradient_png_uri();
        let mut decoder = ImageDecoder::default();
        let contain = decoder.decode(&source, 2, 4, ImageFit::Contain).unwrap();
        let cover = decoder.decode(&source, 2, 4, ImageFit::Cover).unwrap();
        let fill = decoder.decode(&source, 2, 4, ImageFit::Fill).unwrap();

        let contain_pixels = contain.data.as_ref();
        let cover_pixels = cover.data.as_ref();
        let fill_pixels = fill.data.as_ref();
        assert_eq!(contain_pixels[3], 0, "contain leaves transparent letterbox");
        assert_eq!(cover_pixels[3], 255, "cover fills the complete frame");
        assert_eq!(
            &cover_pixels[0..3],
            &[0, 255, 0],
            "cover center-crops source"
        );
        assert_eq!(fill_pixels[3], 255, "fill stretches to the complete frame");
        assert_ne!(
            contain_pixels, cover_pixels,
            "fit mode is part of the cache key"
        );
    }

    #[test]
    fn png_jpeg_and_webp_assets_decode_with_display_scale_dimensions() {
        for (format, mime) in [
            (image::ImageFormat::Png, "png"),
            (image::ImageFormat::Jpeg, "jpeg"),
            (image::ImageFormat::WebP, "webp"),
        ] {
            let source = image::RgbaImage::from_pixel(12, 8, image::Rgba([38, 118, 107, 255]));
            let mut bytes = Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(source)
                .write_to(&mut bytes, format)
                .unwrap();
            let uri = format!(
                "data:image/{mime};base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes.into_inner())
            );
            let image = ImageDecoder::default()
                .decode(&uri, 160, 96, ImageFit::Contain)
                .unwrap();
            assert_eq!((image.width, image.height), (160, 96), "format {mime}");
            assert_eq!(image.data.len(), 160 * 96 * 4, "format {mime}");
        }
    }

    #[test]
    fn bounded_cache_evicts_only_the_least_recently_used_entry() {
        let mut cache = ImageCache::default();
        let image = ImageData {
            data: Blob::new(Arc::new(vec![0; 4])),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: 1,
            height: 1,
        };
        for key in 0..MAX_CACHE_ENTRIES {
            cache.insert(key, image.clone(), 4);
        }
        assert!(cache.get(&0).is_some());
        cache.insert(MAX_CACHE_ENTRIES, image, 4);

        assert!(cache.entries.contains_key(&0), "recent entry is retained");
        assert!(!cache.entries.contains_key(&1), "oldest entry is evicted");
        assert_eq!(cache.entries.len(), MAX_CACHE_ENTRIES);
        assert_eq!(cache.bytes, MAX_CACHE_ENTRIES * 4);
    }

    #[test]
    fn bounded_cache_evicts_until_the_byte_budget_is_met() {
        let mut cache = ImageCache::default();
        let image = ImageData {
            data: Blob::new(Arc::new(vec![0; 4])),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: 1,
            height: 1,
        };
        let item_bytes = MAX_CACHE_BYTES / 2 + 1;
        cache.insert("first", image.clone(), item_bytes);
        cache.insert("second", image, item_bytes);

        assert!(!cache.entries.contains_key("first"));
        assert!(cache.entries.contains_key("second"));
        assert_eq!(cache.bytes, item_bytes);
    }
}
