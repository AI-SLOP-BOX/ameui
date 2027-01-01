use crate::wasm_time::Instant;
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    io::Cursor,
    sync::Arc,
    time::Duration,
};

use base64::Engine as _;
use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

use crate::memory_budget::Budget;
use crate::view::ImageFit;

// A 4 MiB host asset expands to at most 5,592,408 base64 bytes plus its URI prefix.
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
/// REQ-507: eviction is decided by the pure `memory_budget` policy so raster,
/// SVG and any future glyph cache obey the same RAM budget.
pub(crate) struct ImageCache<K> {
    entries: HashMap<K, CacheEntry>,
    bytes: usize,
    clock: u64,
    budget: Budget,
}

impl<K> Default for ImageCache<K> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            clock: 0,
            budget: Budget {
                max_bytes: MAX_CACHE_BYTES,
                max_entries: MAX_CACHE_ENTRIES,
            },
        }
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
    static_animation_probes: HashSet<(u64, u32, u32, ImageFit)>,
}

/// `(frames, delays, decoded_bytes)` yielded by the shared animated-image
/// collector; the tuple stays private to the image module.
type AnimatedFrames = (Vec<ImageData>, Vec<Duration>, usize);

/// Shelf-based texture atlas packer for decoded images & thumbnails backed by [`crate::atlas_packer::AtlasPacker`].
#[derive(Debug, Clone)]
pub struct ImageAtlasPacker {
    width: u32,
    height: u32,
    packer: crate::atlas_packer::AtlasPacker,
    placements: HashMap<String, crate::atlas_packer::AtlasRect>,
}

impl ImageAtlasPacker {
    pub fn new(width: u32, height: u32, padding: u32) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            packer: crate::atlas_packer::AtlasPacker::new(width, height, padding),
            placements: HashMap::new(),
        }
    }

    pub fn allocate_image(
        &mut self,
        key: &str,
        width: u32,
        height: u32,
    ) -> Option<crate::atlas_packer::AtlasRect> {
        if width == 0 || height == 0 {
            return None;
        }
        if let Some(&existing) = self.placements.get(key) {
            return (existing.width == width && existing.height == height).then_some(existing);
        }
        let rect = self.packer.allocate(width, height)?;
        self.placements.insert(key.to_owned(), rect);
        Some(rect)
    }

    pub fn uv_rect(&self, key: &str) -> Option<[f32; 4]> {
        let rect = self.placements.get(key)?;
        Some(rect.normalized_uv(self.width, self.height))
    }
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

    fn oversized_gif_uri() -> String {
        let red = image::Frame::from_parts(
            image::RgbaImage::from_pixel(5000, 1, image::Rgba([255, 0, 0, 255])),
            0,
            0,
            image::Delay::from_numer_denom_ms(100, 1),
        );
        let green = image::Frame::from_parts(
            image::RgbaImage::from_pixel(5000, 1, image::Rgba([0, 255, 0, 255])),
            0,
            0,
            image::Delay::from_numer_denom_ms(100, 1),
        );
        let mut bytes = Cursor::new(Vec::new());
        {
            let mut encoder = image::codecs::gif::GifEncoder::new_with_speed(&mut bytes, 10);
            encoder
                .encode_frames([red, green])
                .expect("gif encoder writes oversized header frames");
        }
        format!(
            "data:image/gif;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes.into_inner())
        )
    }

    fn oversized_apng_uri() -> String {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 5000, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_animated(2, 0).expect("animated encoder");
            encoder.set_frame_delay(3, 10).expect("first frame delay");
            let mut writer = encoder.write_header().expect("apng header");
            let frame = vec![0u8; 5000 * 4];
            writer.write_image_data(&frame).expect("frame 0");
            writer.set_frame_delay(7, 10).expect("second frame delay");
            writer.write_image_data(&frame).expect("frame 1");
            writer.finish().expect("apng footer");
        }
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )
    }

    fn oversized_webp_uri() -> String {
        let mut bytes = base64::engine::general_purpose::STANDARD
            .decode(ANIMATED_WEBP_BASE64)
            .expect("animated webp fixture decodes");
        assert_eq!(&bytes[12..16], b"VP8X");
        bytes[24..27].copy_from_slice(&4999u32.to_le_bytes()[..3]);
        format!(
            "data:image/webp;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )
    }

    #[test]
    fn animated_header_dimensions_are_rejected_before_frame_decode() {
        for (name, source) in [
            ("gif", oversized_gif_uri()),
            ("apng", oversized_apng_uri()),
            ("webp", oversized_webp_uri()),
        ] {
            let mut decoder = ImageDecoder::default();
            let error = decoder
                .decode_animated_frame(&source, 1, 1, ImageFit::Fill)
                .expect_err(&format!("{name} header must be rejected"));
            assert!(
                error.contains("4096 pixel / 16 megapixel"),
                "{name}: {error}"
            );
            assert!(decoder.animations.is_empty(), "{name}");
            assert!(decoder.static_animation_probes.is_empty(), "{name}");
        }
    }

    #[test]
    fn static_animation_probes_are_bounded() {
        let source = gradient_png_uri();
        let mut decoder = ImageDecoder::default();
        for index in 0..MAX_STATIC_ANIMATION_PROBES as u32 + 5 {
            let width = 1 + index % 32;
            let height = 1 + index / 32;
            assert!(
                decoder
                    .decode_animated_frame(&source, width, height, ImageFit::Contain)
                    .expect("static png probe succeeds")
                    .is_none()
            );
            assert!(
                decoder.static_animation_probes.len() <= MAX_STATIC_ANIMATION_PROBES,
                "probe cache exceeds its cap"
            );
        }
        assert!(!decoder.static_animation_probes.is_empty());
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
    fn animated_gif_accepts_uppercase_mime_in_data_uri() {
        let source = gif_uri_two_frames().replacen("data:image/gif;", "data:image/GIF;", 1);
        let frame = ImageDecoder::default()
            .decode_animated_frame(&source, 1, 1, ImageFit::Fill)
            .expect("uppercase GIF data URI decodes")
            .expect("uppercase GIF is recognized as animated");
        assert_eq!(frame.data.as_ref().len(), 4);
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

    #[test]
    fn zero_entry_budget_disables_image_cache_admission() {
        let mut cache = ImageCache::default();
        cache.set_budget(crate::memory_budget::Budget {
            max_bytes: MAX_CACHE_BYTES,
            max_entries: 0,
        });
        let image = ImageData {
            data: Blob::new(Arc::new(vec![0; 4])),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: 1,
            height: 1,
        };
        cache.insert("item", image, 4);
        assert!(cache.entries.is_empty());
        assert_eq!(cache.bytes, 0);
    }

    #[test]
    fn fit_image_handles_zero_dimensions_without_panicking() {
        let zero_src = image::DynamicImage::ImageRgba8(image::RgbaImage::new(0, 0));
        let out = fit_image(zero_src, 32, 32, ImageFit::Cover);
        assert_eq!((out.width(), out.height()), (32, 32));

        let valid_src = image::DynamicImage::ImageRgba8(image::RgbaImage::new(16, 16));
        let out_zero_target = fit_image(valid_src, 0, 16, ImageFit::Contain);
        assert_eq!((out_zero_target.width(), out_zero_target.height()), (0, 16));
    }

    #[test]
    fn image_atlas_packer_allocates_and_computes_uvs() {
        let mut atlas = ImageAtlasPacker::new(256, 256, 2);
        let r1 = atlas.allocate_image("icon_a", 64, 64).unwrap();
        let r2 = atlas.allocate_image("icon_b", 64, 64).unwrap();
        assert_ne!(r1, r2);
        assert_eq!(atlas.allocate_image("icon_a", 64, 64), Some(r1));
        let uv = atlas.uv_rect("icon_a").unwrap();
        assert!(uv[2] > uv[0] && uv[3] > uv[1]);
    }
}

mod part01;
pub use part01::*;
