//! Real application-icon raster loading for the daily-use launcher.
//!
//! This module supplies the *asset side* of launcher icons: a stable asset id
//! per scanned application, a bounded RGBA normalizer, a soft-failing bridge
//! into [`crate::asset::AssetStore`], and — on macOS — a real AppKit-backed
//! rasterizer. It deliberately stays independent of the launcher's glyph
//! fallback (`Command::icon`) — hosts that want a real icon look up [`icon_key`]
//! in the store instead.
//!
//! # macOS icon path
//!
//! With the `NSWorkspace`, `NSImage`, `NSBitmapImageRep` and `NSImageRep`
//! features of `objc2-app-kit` enabled (they are, in this crate's Cargo.toml
//! for macOS targets), [`load_app_icon_rgba`] runs the intended typed path:
//!
//! `NSWorkspace::sharedWorkspace()` → `iconForFile(&NSString::from_str(path))`
//! → `NSImage::TIFFRepresentation()` →
//! `NSBitmapImageRep::imageRepWithData(&tiff)` →
//! `bitmapData()` + `bytesPerRow()` + `samplesPerPixel()` + `pixelsWide()` /
//! `pixelsHigh()` → tightly-packed RGBA8, optionally resampled with the `image`
//! crate. Every step is fail-closed: any missing object, unsupported layout,
//! size overflow or decode error yields `None` rather than a partial image.
//!
//! # Honest residuals
//!
//! * Only macOS produces real icons. The non-macOS `load_app_icon_rgba` is a
//!   stub that always returns `None`; there is no Linux/Windows icon loading
//!   here (glyph fallback remains the host's responsibility).
//! * The AppKit path is feature-gated: building without those `objc2-app-kit`
//!   features would fail to compile rather than silently degrade.
//! * No threads, no caching, no error channel, no new dependencies beyond the
//!   already-declared `objc2-*`/`image` crates.

use crate::{
    asset::{AssetData, AssetKey, AssetMime, AssetStore},
    launcher_filesystem::stable_command_id,
};

/// Namespace prefix for launcher icon asset ids (keeps them distinct from the
/// `app-<hash>` command ids produced by `launcher_filesystem`).
const ICON_ID: &str = "appicon";

/// Maximum width or height of a rasterized icon. Bounds every allocation in
/// this module, including hostile or corrupt dimensions from the loader.
const MAX_ICON_DIMENSION: u32 = 1024;

/// Hard cap on one RGBA buffer: 1024 * 1024 * 4 == 4 MiB, which is also the
/// `asset::MAX_ASSET_BYTES` ceiling before PNG compression is considered.
const MAX_RGBA_BYTES: usize = MAX_ICON_DIMENSION as usize * MAX_ICON_DIMENSION as usize * 4;

/// Source bitmaps can be wider than the RGBA output (e.g. a 1024x1024
/// RGBA16 AppKit rep is 8 MiB), so bound the raw input slice separately. This
/// is still a fixed 32 MiB ceiling — no allocation of this size happens here;
/// it only limits how many bytes we are willing to read from the ObjC buffer.
/// Only the macOS AppKit rasterizer reads this; gating keeps non-macOS builds
/// free of an unused-constant warning.
#[cfg(target_os = "macos")]
const MAX_BITMAP_INPUT_BYTES: usize = MAX_RGBA_BYTES * 8;

/// Stable asset id for an application path (a `.app` bundle path on macOS or a
/// `.desktop` file path elsewhere).
///
/// The id is the launcher's deterministic FNV-1a `stable_command_id` under a
/// dedicated namespace, so it is stable across runs and distinct per path.
/// Empty strings still yield a valid non-empty id.
pub fn icon_key(app_path: &str) -> String {
    stable_command_id(ICON_ID, app_path)
}

/// Copy `pixels` into a tightly-packed RGBA8 buffer of exactly `w * h * 4`
/// bytes, with a hard allocation cap.
///
/// * An exact-size input is copied byte-for-byte, so every channel including
///   alpha is preserved.
/// * A shorter input is zero-padded (transparent black); a longer one is
///   truncated.
/// * Zero width or height yields an empty vector (`0 * h * 4 == 0`).
/// * Dimensions whose product (times four) overflows `usize` or exceeds
///   [`MAX_RGBA_BYTES`] yield an empty vector instead of a huge allocation.
pub fn normalize_rgba(pixels: &[u8], w: u32, h: u32) -> Vec<u8> {
    if w == 0 || h == 0 || w > MAX_ICON_DIMENSION || h > MAX_ICON_DIMENSION {
        return Vec::new();
    }
    let Some(needed) = (w as usize)
        .checked_mul(h as usize)
        .and_then(|count| count.checked_mul(4))
    else {
        return Vec::new();
    };
    if needed > MAX_RGBA_BYTES {
        return Vec::new();
    }
    let mut out = vec![0u8; needed];
    let copy_len = pixels.len().min(needed);
    out[..copy_len].copy_from_slice(&pixels[..copy_len]);
    out
}

/// Decode one IEEE-754 binary16 (half-precision) sample into a unit float,
/// clamped to `[0, 1]`.
///
/// AppKit rasterizes `NSImage` icons into 16-bit floating-point samples
/// (`NSBitmapFormat::FloatingPointSamples`): an opaque alpha channel is the
/// half bit pattern `0x3C00` (exactly `1.0`), not the fixed-point `0xFFFF`.
/// Treating those bytes as 16-bit integers made every opaque pixel read as
/// `0x3C00 >> 8 == 60` (~25% alpha), which rendered the icons almost invisible.
#[cfg(target_os = "macos")]
fn half_to_unit(bits: u16) -> f32 {
    let negative = bits & 0x8000 != 0;
    let exponent = (bits >> 10) & 0x1f;
    let mantissa = f32::from(bits & 0x03ff);
    // Exact power-of-two scaling avoids `powi` in this per-pixel hot path.
    let magnitude = match exponent {
        // Subnormal half: mantissa * 2^-24.
        0 => mantissa / 16_777_216.0,
        31 => {
            if mantissa == 0.0 {
                f32::INFINITY
            } else {
                f32::NAN
            }
        }
        exp if exp >= 15 => (1.0 + mantissa / 1024.0) * (1u32 << (exp - 15)) as f32,
        exp => (1.0 + mantissa / 1024.0) / (1u32 << (15 - exp)) as f32,
    };
    let value = if negative { -magnitude } else { magnitude };
    value.clamp(0.0, 1.0)
}

/// Decode one AppKit `NSBitmapImageRep` into tightly-packed RGBA8.
///
/// Accepts non-planar 1/3/4-sample bitmaps with 8- or 16-bit samples. The
/// 16-bit samples may be fixed-point or IEEE-754 half floats, as selected by
/// `NSBitmapFormat::FloatingPointSamples`; alpha may be first or last, and
/// premultiplied or straight, per the other `NSBitmapFormat` flags. Color is
/// un-premultiplied before PNG encoding because PNG carries straight alpha.
/// Anything else — a null data pointer, a row stride smaller than the pixel
/// count, an unsupported pixel layout or an oversized buffer — fails closed
/// to `None`.
#[cfg(target_os = "macos")]
fn rasterize_bitmap_rep(
    rep: &objc2_app_kit::NSBitmapImageRep,
) -> Option<(Vec<u8>, u32, u32)> {
    use objc2_app_kit::NSBitmapFormat;

    // SAFETY: these are plain property reads on a live, retained Objective-C
    // object. `NSBitmapImageRep` inherits `pixelsWide`/`pixelsHigh` from
    // `NSImageRep`; none of these calls dereference a raw buffer pointer.
    let wide = unsafe { rep.pixelsWide() };
    let high = unsafe { rep.pixelsHigh() };
    let row_bytes = unsafe { rep.bytesPerRow() };
    let samples = unsafe { rep.samplesPerPixel() };
    let bits_per_pixel = unsafe { rep.bitsPerPixel() };
    // SAFETY: `isPlanar`/`bitmapFormat` are simple property reads.
    let planar = unsafe { rep.isPlanar() };
    let format = unsafe { rep.bitmapFormat() };

    if wide <= 0 || high <= 0 || row_bytes <= 0 || planar {
        return None;
    }
    let (w, h) = (wide as u32, high as u32);
    if w > MAX_ICON_DIMENSION || h > MAX_ICON_DIMENSION {
        return None;
    }
    let (row_bytes, samples, bits_per_pixel) =
        (row_bytes as usize, samples as usize, bits_per_pixel as usize);
    if !matches!(samples, 1 | 3 | 4) {
        return None;
    }
    let bits_per_sample = bits_per_pixel / samples;
    if !matches!(bits_per_sample, 8 | 16) {
        return None;
    }
    let sample_bytes = bits_per_sample / 8;
    let min_row = (w as usize)
        .checked_mul(samples)?
        .checked_mul(sample_bytes)?;
    if row_bytes < min_row {
        return None;
    }
    let buffer_len = row_bytes.checked_mul(h as usize)?;
    if buffer_len == 0 || buffer_len > MAX_BITMAP_INPUT_BYTES {
        return None;
    }

    // SAFETY: `bitmapData` returns a pointer to at least
    // `bytesPerRow * pixelsHigh` bytes that stays valid while `rep` is alive
    // (it is retained by the caller for the whole duration of this function).
    // The length was checked above and the pointer is verified non-null before
    // the slice is formed, so every indexed read below is in-bounds.
    let data = unsafe { rep.bitmapData() };
    if data.is_null() {
        return None;
    }
    let src = unsafe { std::slice::from_raw_parts(data, buffer_len) };

    let floating = format.contains(NSBitmapFormat::FloatingPointSamples);
    let alpha_first = format.contains(NSBitmapFormat::AlphaFirst);
    let premultiplied =
        samples == 4 && !format.contains(NSBitmapFormat::AlphaNonpremultiplied);

    // Read one sample as a unit float. 16-bit half samples are decoded as
    // floats; 16-bit fixed samples keep the historical high-byte behavior.
    let sample_unit = |offset: usize| -> f32 {
        if bits_per_sample == 8 {
            f32::from(src[offset]) / 255.0
        } else {
            let bits = u16::from_ne_bytes([src[offset], src[offset + 1]]);
            if floating {
                half_to_unit(bits)
            } else {
                f32::from(bits >> 8) / 255.0
            }
        }
    };

    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    for y in 0..h as usize {
        let row_start = y.checked_mul(row_bytes)?;
        for x in 0..w as usize {
            let px = row_start.checked_add(x.checked_mul(samples * sample_bytes)?)?;
            let dst = (y * w as usize + x) * 4;
            let (mut r, mut g, mut b, a) = match samples {
                4 => {
                    let (a, r, g, b) = if alpha_first {
                        (
                            sample_unit(px),
                            sample_unit(px + sample_bytes),
                            sample_unit(px + 2 * sample_bytes),
                            sample_unit(px + 3 * sample_bytes),
                        )
                    } else {
                        (
                            sample_unit(px + 3 * sample_bytes),
                            sample_unit(px),
                            sample_unit(px + sample_bytes),
                            sample_unit(px + 2 * sample_bytes),
                        )
                    };
                    (r, g, b, a)
                }
                3 => (
                    sample_unit(px),
                    sample_unit(px + sample_bytes),
                    sample_unit(px + 2 * sample_bytes),
                    1.0,
                ),
                // Grayscale source: replicate into R/G/B and force opaque.
                1 => {
                    let gray = sample_unit(px);
                    (gray, gray, gray, 1.0)
                }
                _ => return None,
            };
            // AppKit icons are usually premultiplied; PNG wants straight alpha.
            // Undo the multiply in float space before quantizing, and leave
            // fully transparent pixels at zero color.
            if premultiplied && a > 0.0 {
                r /= a;
                g /= a;
                b /= a;
            }
            rgba[dst] = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[dst + 1] = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[dst + 2] = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[dst + 3] = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    Some((rgba, w, h))
}

/// Sized companion to [`load_app_icon_rgba`], keeping the decoded dimensions
/// available to the PNG encoder in [`fill_asset_store`].
///
/// On macOS this rasterizes a real AppKit icon and resamples it to roughly
/// `size_px` when requested; on every other platform it stays a `None` stub.
/// In both cases the final buffer is passed through [`normalize_rgba`].
#[cfg(target_os = "macos")]
fn load_icon_sized(app_path: &str, size_px: u32) -> Option<RasterIcon> {
    use objc2_app_kit::{NSBitmapImageRep, NSWorkspace};
    use objc2_foundation::NSString;

    // NSWorkspace hands out a generic "unknown file" icon even for paths that
    // do not exist. Fail closed for those so callers only see real app icons;
    // `is_dir()` follows symlinks, so `/Applications/Safari.app` still works.
    if !std::path::Path::new(app_path).is_dir() {
        return None;
    }

    // SAFETY: `sharedWorkspace` and `iconForFile:` are plain Objective-C
    // message sends to live singleton/objects; the `NSString` borrow is valid
    // for the duration of the call and the result is a retained `NSImage`.
    let workspace = unsafe { NSWorkspace::sharedWorkspace() };
    let path = NSString::from_str(app_path);
    let image = unsafe { workspace.iconForFile(&path) };

    // SAFETY: `TIFFRepresentation` is a read-only property of a retained image.
    // It is optional (an empty image can return nil), hence the `?`.
    let tiff = unsafe { image.TIFFRepresentation() }?;
    // SAFETY: `imageRepWithData` is an associated factory method taking a
    // valid `NSData`; a nil result is handled by `?`.
    let rep = unsafe { NSBitmapImageRep::imageRepWithData(&tiff) }?;

    let (mut rgba, mut width, mut height) = rasterize_bitmap_rep(&rep)?;

    // Resample to the requested size whenever it differs from the decoded one.
    // This keeps the output predictable for callers (and for `normalize_rgba`)
    // while still going through the image crate's well-tested resampler.
    let target = size_px.min(MAX_ICON_DIMENSION);
    if target > 0 && (width != target || height != target) {
        let source = image::RgbaImage::from_raw(width, height, rgba)?;
        let resized = image::imageops::resize(
            &source,
            target,
            target,
            image::imageops::FilterType::Lanczos3,
        );
        width = target;
        height = target;
        rgba = resized.into_raw();
    }

    let rgba = normalize_rgba(&rgba, width, height);
    if rgba.is_empty() {
        return None;
    }
    Some(RasterIcon {
        rgba,
        width,
        height,
    })
}

/// Non-macOS sized stub: no real application icons are available here.
#[cfg(not(target_os = "macos"))]
fn load_icon_sized(app_path: &str, size_px: u32) -> Option<RasterIcon> {
    let _ = (app_path, size_px);
    None
}

/// Decoded icon pixels plus their exact dimensions.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RasterIcon {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

/// Load a real application icon as tightly-packed RGBA8 bytes of roughly
/// `size_px` by `size_px`, failing closed to `None` on any error.
///
/// # macOS
///
/// Uses `NSWorkspace::iconForFile:` → `TIFFRepresentation` →
/// `NSBitmapImageRep` and resamples the result with the `image` crate. A
/// missing app, unsupported bitmap layout, size overflow or decode error
/// yields `None`.
///
/// # Other platforms
///
/// No icon loader is available; the stub always returns `None` without
/// touching the filesystem.
#[cfg(target_os = "macos")]
pub fn load_app_icon_rgba(app_path: &str, size_px: u32) -> Option<Vec<u8>> {
    load_icon_sized(app_path, size_px).map(|icon| icon.rgba)
}

/// Non-macOS stub: application icons are only available on macOS in this
/// crate, so this always returns `None` without touching the filesystem.
#[cfg(not(target_os = "macos"))]
pub fn load_app_icon_rgba(app_path: &str, size_px: u32) -> Option<Vec<u8>> {
    let _ = (app_path, size_px);
    None
}

/// Load every available application icon and insert it into `store` under its
/// stable [`icon_key`] at revision 1.
///
/// Icons are PNG-encoded before insertion because [`AssetStore`] carries
/// [`AssetMime`] values, not raw RGBA; the bytes in the store are therefore a
/// PNG image, while [`load_app_icon_rgba`] exposes the raw RGBA form. Any
/// failure (missing icon, bad dimensions, encoding/size error, invalid key) is
/// swallowed: that path is skipped and the count reflects only real inserts.
/// Existing entries for a key are replaced by the fresh revision-1 value.
pub fn fill_asset_store(app_paths: &[String], store: &mut AssetStore, size_px: u32) -> usize {
    let mut loaded = 0usize;
    for app_path in app_paths {
        let Some(icon) = load_icon_sized(app_path, size_px) else {
            continue;
        };
        let Ok(key) = AssetKey::new(icon_key(app_path), 1) else {
            continue;
        };
        let rgba = normalize_rgba(&icon.rgba, icon.width, icon.height);
        let Some(frame) = image::RgbaImage::from_raw(icon.width, icon.height, rgba) else {
            continue;
        };
        let mut png = Vec::new();
        if image::DynamicImage::from(frame)
            .write_with_encoder(image::codecs::png::PngEncoder::new(std::io::Cursor::new(
                &mut png,
            )))
            .is_err()
        {
            continue;
        }
        if let Ok(data) = AssetData::new(AssetMime::Png, png) {
            store.insert(key, Ok(data));
            loaded += 1;
        }
    }
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_key_is_deterministic_and_distinct() {
        let safari = icon_key("/Applications/Safari.app");
        assert_eq!(safari, icon_key("/Applications/Safari.app"));
        assert!(safari.starts_with("appicon-"));
        assert_eq!(safari.len(), "appicon-".len() + 16);
        assert_ne!(safari, icon_key("/Applications/Firefox.app"));
        assert_ne!(icon_key("Name=Firefox"), icon_key(" Firefox.desktop"));
        assert_eq!(safari, stable_command_id(ICON_ID, "/Applications/Safari.app"));
        // Even an empty path produces a valid, non-empty asset id.
        assert!(!icon_key("").is_empty());
    }

    #[test]
    fn normalize_rgba_preserves_length_and_alpha_on_2x2() {
        // Four pixels with deliberately varied alpha values (last byte of each).
        let fixture: [u8; 16] = [
            10, 20, 30, 0, //
            40, 50, 60, 64, //
            70, 80, 90, 200, //
            100, 110, 120, 255, //
        ];
        let exact = normalize_rgba(&fixture, 2, 2);
        assert_eq!(exact.len(), 2 * 2 * 4);
        assert_eq!(exact, fixture, "exact-size inputs must keep every channel");

        let short = normalize_rgba(&fixture[..4], 2, 2);
        assert_eq!(short.len(), 16);
        assert_eq!(&short[..4], &fixture[..4], "first pixel/alpha preserved");
        assert_eq!(short[7], 0, "padding is transparent black");
        assert_eq!(short[15], 0);

        let mut long = fixture.to_vec();
        long.extend_from_slice(&[9, 9, 9, 9]);
        assert_eq!(normalize_rgba(&long, 2, 2), fixture, "extra bytes truncated");

        assert!(normalize_rgba(&fixture, 0, 2).is_empty());
        assert!(normalize_rgba(&fixture, 2, 0).is_empty());
    }

    #[test]
    fn normalize_rgba_caps_hostile_dimensions() {
        let pixel = [1, 2, 3, 4];
        assert!(normalize_rgba(&pixel, u32::MAX, u32::MAX).is_empty());
        assert!(normalize_rgba(&pixel, MAX_ICON_DIMENSION + 1, 1).is_empty());
        let at_cap = normalize_rgba(&pixel, MAX_ICON_DIMENSION, 1);
        assert_eq!(at_cap.len(), MAX_RGBA_BYTES / MAX_ICON_DIMENSION as usize);
        assert_eq!(at_cap[..4], pixel);
    }

    #[test]
    fn fill_asset_store_with_no_paths_returns_zero() {
        let mut store = AssetStore::default();
        assert_eq!(fill_asset_store(&[], &mut store, 64), 0);
        let key = AssetKey::new(icon_key("/Applications/Safari.app"), 1).unwrap();
        assert!(store.get(&key).is_none());
    }

    #[test]
    fn fill_asset_store_fails_softly_on_unloadable_paths() {
        let mut store = AssetStore::default();
        let paths = vec!["/definitely/not/an/app.app".to_owned(), String::new()];
        assert_eq!(fill_asset_store(&paths, &mut store, 64), 0);
        let key = AssetKey::new(icon_key(&paths[0]), 1).unwrap();
        assert!(store.get(&key).is_none());
    }

    /// A real icon must be genuinely opaque, not a faint 25%-alpha ghost.
    /// This pins the AppKit half-float regression: opaque half samples are
    /// `0x3C00` (1.0); reading them as fixed point produced alpha ~60.
    #[cfg(target_os = "macos")]
    fn assert_icon_is_opaque(rgba: &[u8]) {
        assert_eq!(rgba.len() % 4, 0, "RGBA buffer must be pixel-aligned");
        let mut pixels = rgba.chunks_exact(4);
        let max_alpha = pixels.clone().map(|pixel| pixel[3]).max().unwrap_or(0);
        let opaque_count = pixels.clone().filter(|pixel| pixel[3] >= 128).count();
        assert!(
            max_alpha >= 200,
            "max alpha {max_alpha} is too low; the icon would be nearly invisible"
        );
        assert!(
            opaque_count >= 500,
            "only {opaque_count} pixels with alpha >= 128; expected a mostly opaque icon"
        );
        assert!(
            pixels.any(|pixel| pixel[3] >= 128 && (pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)),
            "the opaque area must contain visible color"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn half_to_unit_decodes_ieee_754_binary16() {
        assert_eq!(half_to_unit(0x0000), 0.0); // +0
        assert_eq!(half_to_unit(0x8000), 0.0); // -0, clamped
        assert_eq!(half_to_unit(0x3c00), 1.0); // opaque alpha: the old bug read 0x3c
        assert_eq!(half_to_unit(0x3800), 0.5);
        assert_eq!(half_to_unit(0x3400), 0.25);
        // Smallest subnormal is 2^-24; clamp keeps it representable.
        assert!(half_to_unit(0x0001) > 0.0);
        assert!(half_to_unit(0x0001) < 0.001);
        assert_eq!(half_to_unit(0x7c00), 1.0); // +Inf clamps to opaque
        assert_eq!(half_to_unit(0xfc00), 0.0); // -Inf clamps to transparent
    }

    /// Real-system pin: AppKit must actually rasterize a built-in app icon.
    /// `/Applications/Safari.app` may be a symlink; `iconForFile:` handles that.
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_safari_icon_loads_real_rgba_bytes() {
        let icon = load_app_icon_rgba("/Applications/Safari.app", 64)
            .expect("Safari's icon must rasterize on macOS");
        assert_eq!(icon.len(), 64 * 64 * 4, "unexpected RGBA8 byte count");
        assert_icon_is_opaque(&icon);
    }

    /// Real-system pin: `fill_asset_store` must insert a decodable PNG under the
    /// exact `icon_key`/revision-1 key that `View::AssetImage` looks up. This
    /// guards the "icons load in isolation but never paint" regression from the
    /// store side (the renderer-side bridge is pinned in the launcher example).
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_fill_asset_store_inserts_decodable_png_for_real_app() {
        let path = "/Applications/Safari.app".to_owned();
        let mut store = AssetStore::default();
        let count = fill_asset_store(&[path.clone()], &mut store, 64);
        assert!(count > 0, "Safari's icon must be inserted on macOS");

        let key = AssetKey::new(icon_key(&path), 1).unwrap();
        let data = store
            .get(&key)
            .and_then(|entry| entry.as_ref().ok())
            .expect("the inserted icon must be a successful PNG asset");
        assert_eq!(data.mime, AssetMime::Png);
        assert!(data.bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "bytes must be a real PNG");
        // Prove the payload decodes to a real, opaque raster — a valid PNG
        // header around 25%-alpha ghost pixels must fail this pin.
        let decoded = image::load_from_memory(&data.bytes)
            .expect("PNG bytes decode")
            .to_rgba8();
        assert!(decoded.width() > 0 && decoded.height() > 0);
        assert_icon_is_opaque(&decoded);
    }
}
