//! Real thumbnail / icon generation for the Ame UI filer.
//!
//! This is the visual-quality layer that sits between raw filesystem paths and
//! [`crate::asset::AssetStore`]. Raster files are decoded and downsampled with
//! Lanczos3, then written as PNG; anything that cannot be decoded (including
//! missing, truncated, empty or hostile files) gets a deterministic SVG
//! silhouette placeholder instead. No host callbacks, no OS APIs, no extra
//! dependencies: everything is `image` + `alloc`.
//!
//! ## Kind mapping
//!
//! Placeholder glyphs take [`crate::filer_model::FileKind`] directly, so the
//! filer's existing classification (including host-set `Directory`) is reused
//! unchanged. [`ThumbKind`] is kept as a type alias for callers that prefer the
//! shorter name; both names are the same type.
//!
//! Video decoding is deliberately out of scope: there is no optional ffmpeg
//! dependency in `Cargo.toml`. Static image thumbs + SVG placeholders are
//! enough; hosts that already have a video still-frame pipeline can feed its
//! PNG bytes through `AssetData::new(AssetMime::Png, ..)` unchanged.

#![allow(dead_code)] // consumed by the host filer once module wiring lands

use std::path::{Path, PathBuf};

use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::{ExtendedColorType, ImageEncoder, ImageReader, Limits};

use crate::asset::{
    AssetData, AssetKey, AssetMime, AssetStore, MAX_ASSET_BYTES, MAX_SAFE_ASSET_REVISION,
};
use crate::filer_model::FileKind;

/// Default thumbnail box (pixels on the longest side).
pub const DEFAULT_MAX_PX: u32 = 96;
/// Smallest usable thumbnail box.
pub const MIN_MAX_PX: u32 = 1;
/// Largest thumbnail box we will ever allocate. Hostile `u32::MAX` specs clamp here.
pub const MAX_MAX_PX: u32 = 512;
/// Largest SVG placeholder edge; also keeps generated markup small.
pub const MAX_SVG_PX: u32 = 1024;
/// Decoded-pixel ceiling (64 MP). A hostile header above this is rejected before decode.
pub const MAX_DECODE_PIXELS: u64 = 64_000_000;
/// Per-axis decoded-dimension ceiling, a second guard against header lies.
pub const MAX_DECODE_DIM: u32 = 32_768;

/// Downsample box + encoder quality hint. Both fields are sanitized at use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ThumbSpec {
    pub max_px: u32,
    pub quality: u8,
}

impl Default for ThumbSpec {
    fn default() -> Self {
        Self {
            max_px: DEFAULT_MAX_PX,
            quality: 80,
        }
    }
}

impl ThumbSpec {
    pub fn new(max_px: u32, quality: u8) -> Self {
        Self { max_px, quality }
    }

    /// Clamp untrusted values into safe, bounded ranges. `0` becomes `1`,
    /// `u32::MAX` becomes [`MAX_MAX_PX`], and quality is a 0..=100 hint.
    pub fn sanitized(self) -> Self {
        Self {
            max_px: self.max_px.clamp(MIN_MAX_PX, MAX_MAX_PX),
            quality: self.quality.min(100),
        }
    }
}

/// Stable, dependency-free 64-bit FNV-1a hash. Unlike `RandomState`, the
/// digest does not change between processes, so asset ids survive a restart.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Stable id for `(path, revision)`. The revision is capped at the same safe
/// integer limit as [`crate::asset::AssetKey`] so the id can always be handed
/// to `AssetKey::new` without further validation.
pub fn thumb_key(path: &Path, revision: u64) -> String {
    let hash = fnv1a(path.as_os_str().as_encoded_bytes());
    let safe_revision = revision.min(MAX_SAFE_ASSET_REVISION);
    format!("ft-{hash:016x}-r{safe_revision}")
}

fn sane_dimensions(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= MAX_DECODE_DIM
        && height <= MAX_DECODE_DIM
        && u64::from(width).saturating_mul(u64::from(height)) <= MAX_DECODE_PIXELS
}

/// Two-phase decode: read only the header first, reject absurd pixel counts,
/// then decode with strict allocation limits. This keeps a 100000x100000 PNG
/// header from turning into a 40 GB allocation.
fn decode_capped(path: &Path) -> Option<image::DynamicImage> {
    let probe = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let (header_w, header_h) = probe.into_dimensions().ok()?;
    if !sane_dimensions(header_w, header_h) {
        return None;
    }

    let mut reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECODE_DIM);
    limits.max_image_height = Some(MAX_DECODE_DIM);
    limits.max_alloc = Some(MAX_DECODE_PIXELS.saturating_mul(8));
    reader.limits(limits);

    let image = reader.decode().ok()?;
    if !sane_dimensions(image.width(), image.height()) {
        return None;
    }
    Some(image)
}

/// Fit `(width, height)` inside `max_px` while preserving aspect ratio.
/// Small images are never upscaled. Every result is at least 1x1.
fn fitted_dimensions(width: u32, height: u32, max_px: u32) -> (u32, u32) {
    let limit = f64::from(max_px);
    let scale = (limit / f64::from(width))
        .min(limit / f64::from(height))
        .min(1.0);
    let fitted_w = ((f64::from(width) * scale).floor() as u64)
        .clamp(u64::from(MIN_MAX_PX), u64::from(max_px)) as u32;
    let fitted_h = ((f64::from(height) * scale).floor() as u64)
        .clamp(u64::from(MIN_MAX_PX), u64::from(max_px)) as u32;
    (fitted_w, fitted_h)
}

/// Two-phase bounded decode from raw in-memory bytes (for mobile photo-picker
/// buffers that do not live on a POSIX path).
fn decode_capped_bytes(encoded: &[u8]) -> Option<image::DynamicImage> {
    let probe = ImageReader::new(std::io::Cursor::new(encoded))
        .with_guessed_format()
        .ok()?;
    let (header_w, header_h) = probe.into_dimensions().ok()?;
    if !sane_dimensions(header_w, header_h) {
        return None;
    }
    let mut reader = ImageReader::new(std::io::Cursor::new(encoded))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECODE_DIM);
    limits.max_image_height = Some(MAX_DECODE_DIM);
    limits.max_alloc = Some(MAX_DECODE_PIXELS.saturating_mul(8));
    reader.limits(limits);
    let image = reader.decode().ok()?;
    if !sane_dimensions(image.width(), image.height()) {
        return None;
    }
    Some(image)
}

/// Decodes raw image bytes, downsamples to `spec.max_px` with Lanczos3, and
/// encodes a bounded PNG thumbnail.
pub fn thumbnail_for_bytes(encoded: &[u8], spec: &ThumbSpec) -> Option<Vec<u8>> {
    let spec = spec.sanitized();
    let image = decode_capped_bytes(encoded)?;
    let (target_w, target_h) = fitted_dimensions(image.width(), image.height(), spec.max_px);
    let rgba = image::imageops::resize(
        &image.to_rgba8(),
        target_w,
        target_h,
        image::imageops::FilterType::Lanczos3,
    );
    let compression = match spec.quality {
        0..=39 => CompressionType::Fast,
        40..=84 => CompressionType::Default,
        _ => CompressionType::Best,
    };
    let mut bytes = Vec::with_capacity(
        (target_w as usize)
            .saturating_mul(target_h as usize)
            .saturating_mul(4)
            .saturating_add(256),
    );
    PngEncoder::new_with_quality(&mut bytes, compression, PngFilter::Adaptive)
        .write_image(rgba.as_raw(), target_w, target_h, ExtendedColorType::Rgba8)
        .ok()?;
    if bytes.is_empty() || bytes.len() > MAX_ASSET_BYTES {
        return None;
    }
    Some(bytes)
}

/// Decode `path`, downsample to `spec.max_px` with Lanczos3 and encode PNG.
///
/// Returns `None` (never panics) for missing files, empty/corrupt data,
/// unsupported formats, absurd decoded dimensions and encoding failures.
pub fn thumbnail_for_image(path: &Path, spec: &ThumbSpec) -> Option<Vec<u8>> {
    let spec = spec.sanitized();
    let image = decode_capped(path)?;
    let (target_w, target_h) = fitted_dimensions(image.width(), image.height(), spec.max_px);
    let rgba = image::imageops::resize(
        &image.to_rgba8(),
        target_w,
        target_h,
        image::imageops::FilterType::Lanczos3,
    );

    let compression = match spec.quality {
        0..=39 => CompressionType::Fast,
        40..=84 => CompressionType::Default,
        _ => CompressionType::Best,
    };
    let mut bytes = Vec::with_capacity(
        (target_w as usize)
            .saturating_mul(target_h as usize)
            .saturating_mul(4)
            .saturating_add(256),
    );
    PngEncoder::new_with_quality(&mut bytes, compression, PngFilter::Adaptive)
        .write_image(rgba.as_raw(), target_w, target_h, ExtendedColorType::Rgba8)
        .ok()?;
    if bytes.is_empty() || bytes.len() > MAX_ASSET_BYTES {
        return None;
    }
    Some(bytes)
}

/// Short alias for [`crate::filer_model::FileKind`], the canonical filer kind.
pub type ThumbKind = FileKind;

/// Silhouette markup drawn in a 24x24 viewBox. All shapes stay inside the
/// 0..24 square so the surrounding frame/border is never clipped. Fills are
/// bright (`#e4e4e7`) and outlines light (`#c8c8d0`) so a small 36px tile still
/// reads as a distinct icon instead of a gray smudge on the black panel.
fn glyph(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Image => concat!(
            "<rect x='3' y='5' width='18' height='14' rx='2' fill='none' stroke='#c8c8d0' stroke-width='2.2'/>",
            "<circle cx='8' cy='10' r='1.8' fill='#e4e4e7'/>",
            "<path d='M4 18 L10 12 L14 16 L17 13 L20 18 Z' fill='#e4e4e7'/>",
        ),
        FileKind::Video => concat!(
            "<rect x='2.5' y='5' width='19' height='14' rx='2.5' fill='none' stroke='#c8c8d0' stroke-width='2.2'/>",
            "<path d='M10 9 L16 12 L10 15 Z' fill='#e4e4e7'/>",
        ),
        FileKind::Audio => concat!(
            "<ellipse cx='9' cy='16' rx='3.2' ry='2.2' fill='#e4e4e7'/>",
            "<rect x='11.5' y='6' width='2' height='10' fill='#e4e4e7'/>",
            "<path d='M13.5 7.5 Q17.5 8.5 17.5 11.5' fill='none' stroke='#c8c8d0' stroke-width='2.2' stroke-linecap='round'/>",
        ),
        FileKind::Directory => "<path d='M2 6 h7 l2 2 h11 v11 H2 Z' fill='#e4e4e7'/>",
        FileKind::Document => concat!(
            "<path d='M6 2 h8 l4 4 v16 H6 Z' fill='#e4e4e7'/>",
            "<path d='M14 2 v4 h4' fill='none' stroke='#67676f' stroke-width='2'/>",
        ),
        FileKind::Archive => concat!(
            "<rect x='3' y='4' width='18' height='4' rx='1' fill='#e4e4e7'/>",
            "<rect x='3' y='10' width='18' height='4' rx='1' fill='#e4e4e7'/>",
            "<rect x='3' y='16' width='18' height='4' rx='1' fill='#e4e4e7'/>",
        ),
        FileKind::Code => concat!(
            "<path d='M9 7 L4 12 L9 17' fill='none' stroke='#c8c8d0' stroke-width='2.6' stroke-linecap='round' stroke-linejoin='round'/>",
            "<path d='M15 7 L20 12 L15 17' fill='none' stroke='#c8c8d0' stroke-width='2.6' stroke-linecap='round' stroke-linejoin='round'/>",
        ),
        FileKind::Executable => concat!(
            "<circle cx='12' cy='12' r='9' fill='none' stroke='#c8c8d0' stroke-width='2.2'/>",
            "<path d='M10 8 L16 12 L10 16 Z' fill='#e4e4e7'/>",
        ),
        FileKind::Other => concat!(
            "<path d='M6 2 h8 l4 4 v16 H6 Z' fill='none' stroke='#c8c8d0' stroke-width='2.2' stroke-linejoin='round'/>",
            "<path d='M14 2 v4 h4' fill='none' stroke='#c8c8d0' stroke-width='2.2' stroke-linejoin='round'/>",
        ),
    }
}

/// Restrained per-kind tile tint. The colors are deliberately dark (they sit
/// behind a bright glyph) with restrained per-kind tints: teal for folders,
/// blue for images, violet for video, rose for audio, slate for documents.
fn tile_tint(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Directory => "#14201f",
        FileKind::Image => "#101f2e",
        FileKind::Video => "#1b1630",
        FileKind::Audio => "#2a1420",
        FileKind::Document => "#1a1d24",
        FileKind::Archive => "#1c1c22",
        FileKind::Code => "#10221e",
        FileKind::Executable => "#261217",
        FileKind::Other => "#1a1a20",
    }
}

/// Deterministic SVG silhouette placeholder with the filer's exact 1px hairline
/// and a light edge shadow, matching Kaze's `ThumbFrame` treatment.
///
/// The tile rect fills the whole `0 0 24 24` viewBox and the border is inset by
/// half a pixel on every side, so there is no asymmetric empty margin. The glyph
/// group carries no transform: the paths in [`glyph`] already sit on the 24x24
/// grid, so adding a translate/scale would only shrink and off-centre the icon.
///
/// `size` is clamped into 1..=1024 so a hostile caller cannot emit a gigantic
/// SVG or a zero-sized one. The returned bytes are always valid UTF-8.
pub fn svg_placeholder(kind: FileKind, size: u32) -> Vec<u8> {
    let size = size.clamp(MIN_MAX_PX, MAX_SVG_PX);
    let markup = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 24 24' shape-rendering='geometricPrecision'>\
<rect x='0' y='0' width='24' height='24' rx='4' fill='rgba(0,0,0,0.16)'/>\
<rect x='0' y='0' width='24' height='24' rx='4' fill='rgba(0,0,0,0.10)'/>\
<rect x='0' y='0' width='24' height='24' rx='4' fill='{}'/>\
<g>{}</g>\
<rect x='0.5' y='0.5' width='23' height='23' rx='3.5' fill='none' stroke='rgba(255,255,255,0.15)' stroke-width='1'/>\
</svg>",
        tile_tint(kind),
        glyph(kind)
    );
    markup.into_bytes()
}

/// Populate `store` with one thumbnail per path.
///
/// A decodable image becomes a PNG asset; every other path (including decode
/// failures) becomes an SVG placeholder based on its extension. All errors are
/// soft: a bad path is skipped, not propagated, and the return value is the
/// exact number of assets inserted.
pub fn fill_thumb_store(paths: &[PathBuf], store: &mut AssetStore, spec: &ThumbSpec) -> usize {
    fill_thumb_store_with_kinds(paths, &[], store, spec)
}

/// Like [`fill_thumb_store`], but lets the host supply the authoritative
/// [`FileKind`] for each path. A pure path cannot tell a directory from an
/// extensionless file, so hosts with a directory listing should pass its kinds
/// through here: folders keep the folder glyph and teal tile tint instead of
/// degrading to the generic "Other" placeholder. Missing kinds fall back to
/// extension sniffing, so callers may pass a shorter slice safely.
pub fn fill_thumb_store_with_kinds(
    paths: &[PathBuf],
    kinds: &[FileKind],
    store: &mut AssetStore,
    spec: &ThumbSpec,
) -> usize {
    let spec = spec.sanitized();
    let mut inserted = 0usize;
    for (index, path) in paths.iter().enumerate() {
        let kind = kinds
            .get(index)
            .copied()
            .unwrap_or_else(|| FileKind::from_path(path));
        let data = thumbnail_for_image(path, &spec)
            .and_then(|bytes| AssetData::new(AssetMime::Png, bytes).ok())
            .or_else(|| {
                let placeholder = svg_placeholder(kind, spec.max_px);
                AssetData::new(AssetMime::Svg, placeholder).ok()
            });
        let Some(data) = data else { continue };

        // Revision 0 is part of the id; hosts bump it when the underlying file
        // changes and call this again to replace the entry.
        let Ok(key) = AssetKey::new(thumb_key(path, 0), 0) else {
            continue;
        };
        store.insert(key, Ok(data));
        inserted += 1;
    }
    inserted
}
