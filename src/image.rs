//! Bounded decoding for embedded raster images used by the retained Vello renderer.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    io::Cursor,
    sync::Arc,
    time::{Duration, Instant},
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
// Animation frames multiply image memory, so cap both work per asset and the
// shared retained frame cache independently from the still-image LRU.
const MAX_ANIMATION_FRAMES: usize = 48;
const MAX_ANIMATION_BYTES: usize = 32 * 1024 * 1024;

struct AnimatedEntry {
    source: Arc<str>,
    frames: Vec<ImageData>,
    delays: Vec<Duration>,
    duration: Duration,
    started: Instant,
    bytes: usize,
}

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
/// PNG, JPEG, WebP, and GIF data URIs are supported; multi-frame GIF, APNG
/// and animated WebP playback share one bounded animation cache. Network URLs
/// and filesystem paths are not loaded by the renderer; callers can load them
/// themselves and pass data URIs.
#[derive(Default)]
pub struct ImageDecoder {
    cache: ImageCache<(u64, u32, u32, ImageFit)>,
    animations: HashMap<(u64, u32, u32, ImageFit), AnimatedEntry>,
    animation_cache_bytes: usize,
}

/// `(frames, delays, decoded_bytes)` yielded by the shared animated-image
/// collector; the tuple stays private to the image module.
type AnimatedFrames = (Vec<ImageData>, Vec<Duration>, usize);

impl ImageDecoder {
    pub(crate) fn cache_stats(&self) -> (usize, usize) {
        self.cache.stats()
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
    fn decode_animated_frames(
        encoded: &[u8],
        kind: &str,
        width: u32,
        height: u32,
        fit: ImageFit,
    ) -> Result<Option<AnimatedFrames>, String> {
        match kind {
            "gif" => Self::collect_frames(
                image::codecs::gif::GifDecoder::new(Cursor::new(encoded))
                    .map_err(|error| format!("invalid GIF data: {error}"))?,
                width,
                height,
                fit,
            ),
            "png" => {
                let decoder = image::codecs::png::PngDecoder::new(Cursor::new(encoded))
                    .map_err(|error| format!("invalid PNG data: {error}"))?;
                // Static PNGs are not animated; the decoder yields zero
                // animation frames and `collect_frames` returns None (same
                // contract as the GIF path).
                let apng = decoder
                    .apng()
                    .map_err(|error| format!("invalid APNG data: {error}"))?;
                Self::collect_frames(apng, width, height, fit)
            }
            "webp" => Self::collect_frames(
                image::codecs::webp::WebPDecoder::new(Cursor::new(encoded))
                    .map_err(|error| format!("invalid WebP data: {error}"))?,
                width,
                height,
                fit,
            ),
            _ => unreachable!(),
        }
    }

    /// Shared bounded-frame collector used by the GIF/APNG/animated-WebP
    /// paths; all three decoders implement `image::AnimationDecoder<'_>`.
    fn collect_frames<'a, D: image::AnimationDecoder<'a>>(
        decoder: D,
        width: u32,
        height: u32,
        fit: ImageFit,
    ) -> Result<Option<AnimatedFrames>, String> {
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

fn fit_image(
    decoded: image::DynamicImage,
    width: u32,
    height: u32,
    fit: ImageFit,
) -> image::RgbaImage {
    let source_width = decoded.width();
    let source_height = decoded.height();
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

    fn gif_uri_two_frames() -> String {
        let red = image::Frame::from_parts(
            image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 0, 255])),
            0,
            0,
            image::Delay::from_numer_denom_ms(100, 1),
        );
        let green = image::Frame::from_parts(
            image::RgbaImage::from_pixel(1, 1, image::Rgba([0, 255, 0, 255])),
            0,
            0,
            image::Delay::from_numer_denom_ms(100, 1),
        );
        let mut bytes = Cursor::new(Vec::new());
        {
            let mut encoder = image::codecs::gif::GifEncoder::new_with_speed(&mut bytes, 10);
            encoder
                .encode_frames([red, green])
                .expect("gif encoder writes two frames");
        }
        format!(
            "data:image/gif;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes.into_inner())
        )
    }

    fn apng_uri_two_frames() -> String {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_animated(2, 0).expect("animated encoder");
            encoder.set_frame_delay(3, 10).expect("first frame delay");
            let mut writer = encoder.write_header().expect("apng header");
            writer
                .write_image_data(&[255, 0, 0, 255, 0, 255, 0, 255])
                .expect("frame 0");
            writer.set_frame_delay(7, 10).expect("second frame delay");
            writer
                .write_image_data(&[0, 0, 255, 255, 255, 255, 0, 255])
                .expect("frame 1");
            writer.finish().expect("apng footer");
        }
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )
    }

    #[test]
    fn animated_gif_decodes_bounded_frames() {
        let source = gif_uri_two_frames();
        let frame = ImageDecoder::default()
            .decode_animated_frame(&source, 1, 1, ImageFit::Fill)
            .expect("decode_animated_frame succeeds")
            .expect("gif yields at least one frame");
        let pixels = frame.data.as_ref();
        let is_red = pixels == [255, 0, 0, 255];
        let is_green = pixels == [0, 255, 0, 255];
        assert!(
            is_red || is_green,
            "frame is one of the two fixture colors, got {pixels:?}"
        );
    }

    #[test]
    fn asset_mime_gif_round_trips_through_parse_and_as_str() {
        assert_eq!(crate::asset::AssetMime::Gif.as_str(), "image/gif");
        assert_eq!(
            crate::asset::AssetMime::parse("image/gif"),
            Ok(crate::asset::AssetMime::Gif)
        );
    }

    #[test]
    fn animated_apng_decodes_bounded_frames() {
        let source = apng_uri_two_frames();
        let frame = ImageDecoder::default()
            .decode_animated_frame(&source, 2, 1, ImageFit::Fill)
            .expect("decode_animated_frame succeeds")
            .expect("apng yields at least one frame");
        let pixels = frame.data.as_ref();
        assert_eq!(&pixels[0..4], &[255, 0, 0, 255]);
        assert_eq!(&pixels[4..8], &[0, 255, 0, 255]);
    }

    /// 2-frame 1x1 animated WebP (VP8X/ANMF), 50 ms per frame, infinite loop.
    /// Encoded locally via libwebp 1.6.0 (img2webp red.webp green.webp -loop 0).
    const ANIMATED_WEBP_BASE64: &str = "UklGRoQAAABXRUJQVlA4WAoAAAACAAAAAAAAAAAAQU5JTQYAAAD/////AABBTk1GKAAAAAAAAAAAAAAAAAAAADIAAAJWUDhMDwAAAC8AAAAABxD9j/4HIqL/AQBBTk1GKAAAAAAAAAAAAAAAAAAAADIAAABWUDhMDwAAAC8AAAAAB9D/iP4HIqL/AQA=";

    #[test]
    fn animated_webp_decodes_bounded_frames() {
        let source = format!("data:image/webp;base64,{ANIMATED_WEBP_BASE64}");
        let frame = ImageDecoder::default()
            .decode_animated_frame(&source, 1, 1, ImageFit::Contain)
            .expect("decode_animated_frame succeeds")
            .expect("animated WebP yields at least one frame");
        // The fixture alternates red and green frames; both decode to a
        // 1x1 RGBA buffer. The elapsed position selects one of them.
        let pixels = frame.data.as_ref();
        assert_eq!(pixels.len(), 4, "1x1 RGBA pixel is 4 bytes");
        let is_red = pixels == [255, 0, 0, 255];
        let is_green = pixels == [0, 255, 0, 255];
        assert!(
            is_red || is_green,
            "frame is one of the two fixture colors, got {:?}",
            pixels
        );
    }

    #[test]
    fn static_webp_is_not_treated_as_animated() {
        // A static WebP (single frame) yields zero animation frames, so
        // decode_animated_frame must return None — same contract as static PNG.
        // Transcode the built-in PNG fixture into WebP through the image crate.
        let source = gradient_png_uri();
        let payload = source.split(',').nth(1).expect("data uri has a payload");
        let png_bytes = base64::engine::general_purpose::STANDARD
            .decode(payload)
            .unwrap();
        let decoded = image::load_from_memory(&png_bytes).expect("png fixture decodes");
        let mut webp_bytes = Cursor::new(Vec::new());
        decoded
            .write_to(&mut webp_bytes, image::ImageFormat::WebP)
            .expect("webp encodes");
        let webp_uri = format!(
            "data:image/webp;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(webp_bytes.into_inner())
        );
        let frame = ImageDecoder::default()
            .decode_animated_frame(&webp_uri, 4, 2, ImageFit::Contain)
            .expect("decode_animated_frame succeeds for static webp");
        assert!(frame.is_none());
    }

    #[test]
    fn static_png_is_not_treated_as_animated() {
        // A static APNG's iterator is empty, so decode_animated_frame must
        // return None — mirroring the encoded-GIF contract.
        let source = gradient_png_uri();
        let frame = ImageDecoder::default()
            .decode_animated_frame(&source, 4, 2, ImageFit::Contain)
            .expect("decode_animated_frame succeeds");
        assert!(frame.is_none());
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
