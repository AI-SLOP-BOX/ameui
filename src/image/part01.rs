pub use super::*;

use crate::memory_budget::{capped_decode_size, evict_until_budget};

pub const MAX_SOURCE_BYTES: usize = 5_592_450;
pub const MAX_DIMENSION: u32 = 4096;
pub const MAX_PIXELS: u64 = 16 * 1024 * 1024;
/// Maximum source axis accepted by [`ImageDecoder::decode_thumbnail`] so
/// ordinary high-resolution phone photos (>4096px) can be downsampled safely.
pub const MAX_THUMBNAIL_SOURCE_DIM: u32 = 16_384;
/// Maximum source pixel count accepted before thumbnail decode (64 MP).
pub const MAX_THUMBNAIL_SOURCE_PIXELS: u64 = 64_000_000;
pub const MAX_CACHE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_CACHE_ENTRIES: usize = 32;
// Animation frames multiply image memory, so cap both work per asset and the
// shared retained frame cache independently from the still-image LRU.
pub const MAX_ANIMATION_FRAMES: usize = 48;
pub const MAX_ANIMATION_BYTES: usize = 32 * 1024 * 1024;
// Bounded cache of sources already known to be static so repeated animation
// probes do not re-decode them on every frame.
pub const MAX_STATIC_ANIMATION_PROBES: usize = 64;

impl<K: Clone + Eq + Hash> ImageCache<K> {
    pub(crate) fn stats(&self) -> (usize, usize) {
        (self.entries.len(), self.bytes)
    }

    #[cfg(test)]
    #[cfg_attr(not(feature = "svg"), allow(dead_code))]
    pub(crate) fn set_budget(&mut self, budget: crate::memory_budget::Budget) {
        self.budget = budget;
    }

    #[cfg(test)]
    #[cfg_attr(not(feature = "svg"), allow(dead_code))]
    pub(crate) fn contains_source(&self, key: &K, source: &str) -> bool {
        self.entries
            .get(key)
            .is_some_and(|entry| entry.source.as_deref() == Some(source))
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

    pub fn insert_inner(
        &mut self,
        key: K,
        source: Option<Arc<str>>,
        image: ImageData,
        bytes: usize,
    ) {
        if bytes > self.budget.max_bytes || self.budget.max_entries == 0 {
            return;
        }
        if let Some(previous) = self.entries.remove(&key) {
            self.bytes = self.bytes.saturating_sub(previous.bytes);
        }
        // REQ-507: the shared pure LRU policy picks the oldest residents to
        // drop before this entry is admitted. The helper only reads usage;
        // this cache owns the map mutation and byte accounting.
        let usage: Vec<_> = self
            .entries
            .iter()
            .map(|(key, entry)| (key.clone(), entry.bytes, entry.last_used))
            .collect();
        for oldest in evict_until_budget(&usage, self.budget, bytes) {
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

impl ImageDecoder {
    pub(crate) fn cache_stats(&self) -> (usize, usize) {
        self.cache.stats()
    }

    /// REQ-507: clamps a requested display frame to the decoder's hard caps.
    /// `decode` itself rejects oversized frames; hosts that prefer to shrink a
    /// frame (so the decode never exceeds the display box) can use this first.
    pub fn capped_display_size(&self, width: u32, height: u32) -> (u32, u32) {
        capped_decode_size((width, height), MAX_DIMENSION, MAX_PIXELS)
    }

    pub(crate) fn decode_animated_frame(
        &mut self,
        source: &str,
        width: u32,
        height: u32,
        fit: ImageFit,
    ) -> Result<Option<ImageData>, String> {
        let kind = if source.starts_with("data:image/gif;base64,") {
            "gif"
        } else if source.starts_with("data:image/png;base64,") {
            "png"
        } else if source.starts_with("data:image/webp;base64,") {
            "webp"
        } else {
            return Ok(None);
        };
        validate_dimensions(width, height)?;
        if source.len() > MAX_SOURCE_BYTES {
            return Err("animated image data URI exceeds the 4 MiB source limit".to_owned());
        }
        let key = (source_fingerprint(source), width, height, fit);
        if self.static_animation_probes.contains(&key) {
            return Ok(None);
        }
        if self
            .animations
            .get(&key)
            .is_some_and(|entry| entry.source.as_ref() != source)
            && let Some(previous) = self.animations.remove(&key)
        {
            self.animation_cache_bytes = self.animation_cache_bytes.saturating_sub(previous.bytes);
        }
        if !self.animations.contains_key(&key) {
            let payload = match kind {
                "gif" => source.strip_prefix("data:image/gif;base64,"),
                "png" => source.strip_prefix("data:image/png;base64,"),
                "webp" => source.strip_prefix("data:image/webp;base64,"),
                _ => unreachable!(),
            }
            .ok_or_else(|| "animated image source must be a base64 data URI".to_owned())?;
            let encoded = base64::engine::general_purpose::STANDARD
                .decode(payload)
                .map_err(|error| format!("invalid base64 animated image data: {error}"))?;
            let Some((frames, delays, bytes)) =
                Self::decode_animated_frames(&encoded, kind, width, height, fit)?
            else {
                if self.static_animation_probes.len() >= MAX_STATIC_ANIMATION_PROBES {
                    self.static_animation_probes.clear();
                }
                self.static_animation_probes.insert(key);
                return Ok(None);
            };
            let duration = delays
                .iter()
                .copied()
                .fold(Duration::ZERO, |sum, delay| sum + delay);
            while self.animations.len() >= 4
                || self.animation_cache_bytes.saturating_add(bytes) > MAX_ANIMATION_BYTES
            {
                let oldest = self
                    .animations
                    .iter()
                    .min_by_key(|(_, entry)| entry.started)
                    .map(|(key, _)| *key);
                let Some(oldest) = oldest else { break };
                if let Some(removed) = self.animations.remove(&oldest) {
                    self.animation_cache_bytes =
                        self.animation_cache_bytes.saturating_sub(removed.bytes);
                }
            }
            self.animation_cache_bytes = self.animation_cache_bytes.saturating_add(bytes);
            self.animations.insert(
                key,
                AnimatedEntry {
                    source: Arc::from(source),
                    frames,
                    delays,
                    duration,
                    started: Instant::now(),
                    bytes,
                },
            );
        }
        let entry = self
            .animations
            .get_mut(&key)
            .expect("animation inserted above");
        if entry.source.as_ref() != source {
            return Ok(None);
        }
        let mut position = entry.started.elapsed().as_nanos() % entry.duration.as_nanos().max(1);
        let mut selected = 0;
        for (index, delay) in entry.delays.iter().enumerate() {
            if position < delay.as_nanos() {
                selected = index;
                break;
            }
            position -= delay.as_nanos();
        }
        Ok(entry.frames.get(selected).cloned())
    }

    /// Decode a bounded animated image (GIF, APNG, animated WebP) into fitted
    /// frames. Returns `None` when the source is a valid but static image
    /// (fewer than two frames), mirroring GIF's prior contract.
    pub fn decode_animated_frames(
        encoded: &[u8],
        kind: &str,
        width: u32,
        height: u32,
        fit: ImageFit,
    ) -> Result<Option<AnimatedFrames>, String> {
        validate_dimensions(width, height)?;
        let max_encoded = usize::try_from(MAX_PIXELS)
            .unwrap_or(usize::MAX)
            .saturating_mul(4);
        if encoded.len() > max_encoded {
            return Err("encoded animated image exceeds the 64 MiB decode limit".to_owned());
        }
        let format = match kind {
            "gif" => image::ImageFormat::Gif,
            "png" => image::ImageFormat::Png,
            "webp" => image::ImageFormat::WebP,
            _ => return Err(format!("unsupported animated image kind: {kind}")),
        };
        probe_image_dimensions(encoded, format)?;
        let limits = decode_limits(MAX_DIMENSION, MAX_PIXELS);
        match kind {
            "gif" => {
                let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(encoded))
                    .map_err(|error| format!("invalid GIF data: {error}"))?;
                image::ImageDecoder::set_limits(&mut decoder, limits)
                    .map_err(|error| format!("invalid GIF data: {error}"))?;
                Self::collect_frames(decoder, width, height, fit)
            }
            "png" => {
                let decoder =
                    image::codecs::png::PngDecoder::with_limits(Cursor::new(encoded), limits)
                        .map_err(|error| format!("invalid PNG data: {error}"))?;
                // Static PNGs are not animated; the decoder yields zero
                // animation frames and `collect_frames` returns None (same
                // contract as the GIF path).
                let apng = decoder
                    .apng()
                    .map_err(|error| format!("invalid APNG data: {error}"))?;
                Self::collect_frames(apng, width, height, fit)
            }
            "webp" => {
                let mut decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(encoded))
                    .map_err(|error| format!("invalid WebP data: {error}"))?;
                image::ImageDecoder::set_limits(&mut decoder, limits)
                    .map_err(|error| format!("invalid WebP data: {error}"))?;
                Self::collect_frames(decoder, width, height, fit)
            }
            _ => unreachable!(),
        }
    }

    /// Shared bounded-frame collector used by the GIF/APNG/animated-WebP
    /// paths; all three decoders implement `image::AnimationDecoder<'_>`.
    pub fn collect_frames<'a, D: image::AnimationDecoder<'a>>(
        decoder: D,
        width: u32,
        height: u32,
        fit: ImageFit,
    ) -> Result<Option<AnimatedFrames>, String> {
        validate_dimensions(width, height)?;
        let mut frames = Vec::new();
        let mut delays = Vec::new();
        let mut bytes = 0usize;
        for frame in image::AnimationDecoder::into_frames(decoder).take(MAX_ANIMATION_FRAMES + 1) {
            let frame = frame.map_err(|error| format!("invalid animated frame: {error}"))?;
            if frames.len() == MAX_ANIMATION_FRAMES {
                return Err("animated image exceeds the 48-frame limit".to_owned());
            }
            let (numerator, denominator) = frame.delay().numer_denom_ms();
            let buffer = frame.into_buffer();
            if buffer.width() == 0 || buffer.height() == 0 {
                return Err("animated frame has zero width or height".to_owned());
            }
            if buffer.width() > MAX_DIMENSION
                || buffer.height() > MAX_DIMENSION
                || u64::from(buffer.width()) * u64::from(buffer.height()) > MAX_PIXELS
            {
                return Err("animated frame exceeds the 4096 pixel / 16 megapixel limit".to_owned());
            }
            let fitted = fit_image(image::DynamicImage::ImageRgba8(buffer), width, height, fit);
            let rgba = fitted.into_raw();
            bytes = bytes.saturating_add(rgba.len());
            if bytes > MAX_ANIMATION_BYTES {
                return Err("decoded animated frames exceed the 32 MiB animation limit".to_owned());
            }
            frames.push(ImageData {
                data: Blob::new(Arc::new(rgba)),
                format: ImageFormat::Rgba8,
                alpha_type: ImageAlphaType::Alpha,
                width,
                height,
            });
            let millis = if denominator == 0 {
                100
            } else {
                let (divided, overflowed) = numerator.overflowing_div(denominator);
                if overflowed { u32::MAX } else { divided }
            };
            delays.push(Duration::from_millis(u64::from(millis.max(10))));
        }
        if frames.len() < 2 {
            return Ok(None);
        }
        Ok(Some((frames, delays, bytes)))
    }

    /// Decodes a bounded thumbnail from raw encoded bytes, accepting phone
    /// photos larger than [`MAX_DIMENSION`] (up to [`MAX_THUMBNAIL_SOURCE_DIM`]
    /// and [`MAX_THUMBNAIL_SOURCE_PIXELS`]) after probing header dimensions
    /// first to avoid unbounded allocations on corrupt or oversized inputs.
    pub fn decode_thumbnail_bytes(
        encoded: &[u8],
        format: image::ImageFormat,
        width: u32,
        height: u32,
        fit: ImageFit,
    ) -> Result<ImageData, String> {
        validate_dimensions(width, height)?;
        let (header_w, header_h) = image::ImageReader::with_format(Cursor::new(encoded), format)
            .into_dimensions()
            .map_err(|error| format!("invalid image data: {error}"))?;
        if header_w == 0 || header_h == 0 {
            return Err("source image has zero width or height".to_owned());
        }
        if header_w > MAX_THUMBNAIL_SOURCE_DIM
            || header_h > MAX_THUMBNAIL_SOURCE_DIM
            || u64::from(header_w) * u64::from(header_h) > MAX_THUMBNAIL_SOURCE_PIXELS
        {
            return Err(format!(
                "source image exceeds the {MAX_THUMBNAIL_SOURCE_DIM} pixel / 64 megapixel thumbnail limit"
            ));
        }
        let mut reader = image::ImageReader::with_format(Cursor::new(encoded), format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_THUMBNAIL_SOURCE_DIM);
        limits.max_image_height = Some(MAX_THUMBNAIL_SOURCE_DIM);
        limits.max_alloc = Some(MAX_THUMBNAIL_SOURCE_PIXELS.saturating_mul(8));
        reader.limits(limits);
        let decoded = reader
            .decode()
            .map_err(|error| format!("invalid image data: {error}"))?;
        let canvas = fit_image(decoded, width, height, fit);
        Ok(ImageData {
            data: Blob::new(Arc::new(canvas.into_raw())),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width,
            height,
        })
    }

    /// Data-URI convenience wrapper around [`Self::decode_thumbnail_bytes`]
    /// with caching.
    pub fn decode_thumbnail(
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
            "gif" => image::ImageFormat::Gif,
            _ => return Err(format!("unsupported image MIME type: image/{mime}")),
        };
        let encoded = base64::engine::general_purpose::STANDARD
            .decode(payload)
            .map_err(|error| format!("invalid base64 image data: {error}"))?;
        let data = Self::decode_thumbnail_bytes(&encoded, format, width, height, fit)?;
        let cache_bytes = pixel_bytes(width, height)?.saturating_add(source.len());
        self.cache
            .insert_source(key, Arc::from(source), data.clone(), cache_bytes);
        Ok(data)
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
            "gif" => image::ImageFormat::Gif,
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
        probe_image_dimensions(&encoded, format)?;
        let mut reader = image::ImageReader::with_format(Cursor::new(&encoded), format);
        reader.limits(decode_limits(MAX_DIMENSION, MAX_PIXELS));
        let decoded = reader
            .decode()
            .map_err(|error| format!("invalid image data: {error}"))?;
        if decoded.width() == 0 || decoded.height() == 0 {
            return Err("source image has zero width or height".to_owned());
        }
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

pub fn fit_image(
    decoded: image::DynamicImage,
    width: u32,
    height: u32,
    fit: ImageFit,
) -> image::RgbaImage {
    let source_width = decoded.width();
    let source_height = decoded.height();
    if source_width == 0 || source_height == 0 || width == 0 || height == 0 {
        return image::RgbaImage::new(width.min(MAX_DIMENSION), height.min(MAX_DIMENSION));
    }
    let source_ratio = source_width as f64 / source_height as f64;
    let target_ratio = width as f64 / height as f64;
    match fit {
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
                    .clamp(1.0, source_width as f64) as u32;
                decoded.crop_imm(
                    (source_width - crop_width) / 2,
                    0,
                    crop_width,
                    source_height,
                )
            } else {
                let crop_height = (source_width as f64 / target_ratio)
                    .round()
                    .clamp(1.0, source_height as f64) as u32;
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
    }
}

fn decode_limits(max_dimension: u32, max_pixels: u64) -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max_dimension);
    limits.max_image_height = Some(max_dimension);
    limits.max_alloc = Some(max_pixels.saturating_mul(8));
    limits
}

fn probe_image_dimensions(
    encoded: &[u8],
    format: image::ImageFormat,
) -> Result<(u32, u32), String> {
    let (width, height) = image::ImageReader::with_format(Cursor::new(encoded), format)
        .into_dimensions()
        .map_err(|error| format!("invalid image data: {error}"))?;
    if width == 0 || height == 0 {
        return Err("source image has zero width or height".to_owned());
    }
    if width > MAX_DIMENSION
        || height > MAX_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        return Err("source image exceeds the 4096 pixel / 16 megapixel limit".to_owned());
    }
    Ok((width, height))
}

pub fn validate_dimensions(width: u32, height: u32) -> Result<(), String> {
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

pub fn pixel_bytes(width: u32, height: u32) -> Result<usize, String> {
    width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .and_then(|bytes| usize::try_from(bytes).ok())
        .ok_or_else(|| "image byte size overflow".to_owned())
}
