//! Pins for real filer thumbnail generation (`src/filer_thumbnails.rs`).
//!
//! Fixture-first: every raster case writes a tiny PNG with `image` into a
//! unique temp dir, then checks the emitted bytes. No GPU, no host, no ffmpeg.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ame_ui::asset::{AssetKey, AssetMime, AssetStore, MAX_SAFE_ASSET_REVISION};
use ame_ui::filer_thumbnails::{self, DEFAULT_MAX_PX, ThumbKind, ThumbSpec};
use image::{ImageEncoder, Rgba, RgbaImage};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "ameui-filer-thumbs-{tag}-{}-{seq}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create fixture dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_png(path: &Path, image: &RgbaImage) {
    let file = std::fs::File::create(path).expect("create fixture png");
    image::codecs::png::PngEncoder::new(file)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )
        .expect("write fixture png");
}

fn gradient(width: u32, height: u32) -> RgbaImage {
    let mut image = RgbaImage::new(width, height);
    for (y, row) in image.enumerate_rows_mut() {
        for (x, _y, pixel) in row {
            *pixel = Rgba([x as u8, y as u8, 128, 255]);
        }
    }
    image
}

fn decoded_dimensions(bytes: &[u8]) -> (u32, u32) {
    let image = image::load_from_memory(bytes).expect("thumbnail is a valid image");
    (image.width(), image.height())
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn png_chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + body.len());
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(body);
    let mut checksum = Vec::with_capacity(4 + body.len());
    checksum.extend_from_slice(tag);
    checksum.extend_from_slice(body);
    out.extend_from_slice(&crc32(&checksum).to_be_bytes());
    out
}

#[test]
fn real_png_thumbnail_is_bounded_nonempty_and_keeps_aspect() {
    let dir = TempDir::new("real");
    let path = dir.path().join("wide.png");
    write_png(&path, &gradient(200, 100));

    let spec = ThumbSpec::new(64, 80);
    let bytes = filer_thumbnails::thumbnail_for_image(&path, &spec).expect("thumbnail generated");
    assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]));
    let (width, height) = decoded_dimensions(&bytes);
    assert!(width <= 64 && height <= 64, "bounded by max_px: {width}x{height}");
    assert!(width > height, "landscape aspect preserved: {width}x{height}");
    assert!((width as f64 / height as f64 - 2.0).abs() < 0.15);
}

#[test]
fn portrait_image_is_fitted_without_upscaling() {
    let dir = TempDir::new("portrait");
    let path = dir.path().join("tall.png");
    write_png(&path, &gradient(30, 120));

    let bytes = filer_thumbnails::thumbnail_for_image(&path, &ThumbSpec::new(60, 90))
        .expect("thumbnail generated");
    let (width, height) = decoded_dimensions(&bytes);
    assert_eq!((width, height), (15, 60));

    let tiny = dir.path().join("tiny.png");
    write_png(&tiny, &gradient(8, 4));
    let bytes = filer_thumbnails::thumbnail_for_image(&tiny, &ThumbSpec::new(96, 80))
        .expect("thumbnail generated");
    assert_eq!(decoded_dimensions(&bytes), (8, 4), "small images are not upscaled");
}

#[test]
fn corrupt_empty_and_missing_files_return_none() {
    let dir = TempDir::new("bad");
    let corrupt = dir.path().join("corrupt.png");
    std::fs::write(&corrupt, b"this is definitely not a png").expect("write corrupt");
    let empty = dir.path().join("empty.png");
    std::fs::write(&empty, b"").expect("write empty");
    let missing = dir.path().join("missing.png");
    let spec = ThumbSpec::default();

    assert!(filer_thumbnails::thumbnail_for_image(&corrupt, &spec).is_none());
    assert!(filer_thumbnails::thumbnail_for_image(&empty, &spec).is_none());
    assert!(filer_thumbnails::thumbnail_for_image(&missing, &spec).is_none());
}

#[test]
fn hostile_spec_stays_bounded_and_never_panics() {
    let dir = TempDir::new("spec");
    let path = dir.path().join("image.png");
    write_png(&path, &gradient(40, 12));

    for (max_px, quality) in [(0, 0), (u32::MAX, 255)] {
        let spec = ThumbSpec::new(max_px, quality);
        let bytes = filer_thumbnails::thumbnail_for_image(&path, &spec)
            .expect("sanitized spec still decodes");
        let (width, height) = decoded_dimensions(&bytes);
        assert!(width >= 1 && height >= 1, "at least one pixel");
        assert!(width <= 512 && height <= 512, "hostile max_px clamped");
        assert!((width, height) != (0, 0));
    }
    let sanitized = ThumbSpec::new(0, 255).sanitized();
    assert_eq!(sanitized.max_px, 1);
    assert_eq!(sanitized.quality, 100);
    assert_eq!(ThumbSpec::default().max_px, DEFAULT_MAX_PX);
}

#[test]
fn oversized_declared_dimensions_are_rejected_before_decode() {
    let dir = TempDir::new("hostile-header");
    let path = dir.path().join("huge.png");
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&100_000u32.to_be_bytes());
    ihdr.extend_from_slice(&100_000u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    bytes.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    bytes.extend_from_slice(&png_chunk(b"IEND", &[]));
    std::fs::write(&path, bytes).expect("write hostile png header");

    assert!(
        filer_thumbnails::thumbnail_for_image(&path, &ThumbSpec::default()).is_none(),
        "10 gigapixel declared header must fail closed"
    );
}

#[test]
fn svg_placeholder_has_border_shadow_and_finite_dimensions() {
    const MARKS: [ThumbKind; 9] = [
        ThumbKind::Image,
        ThumbKind::Video,
        ThumbKind::Audio,
        ThumbKind::Directory,
        ThumbKind::Document,
        ThumbKind::Archive,
        ThumbKind::Code,
        ThumbKind::Executable,
        ThumbKind::Other,
    ];
    for kind in MARKS {
        let svg = String::from_utf8(filer_thumbnails::svg_placeholder(kind, 96))
            .expect("placeholder is UTF-8");
        assert!(svg.contains("stroke='rgba(255,255,255,0.15)'"), "hairline border");
        assert!(svg.contains("stroke-width='1'"), "1px border");
        assert!(svg.contains("fill='rgba(0,0,0,0.16)'"), "light offset shadow");
        assert!(svg.contains("<path") || svg.contains("<rect"), "silhouette glyph present");
        assert!(svg.contains("width='96'") && svg.contains("height='96'"));
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "finite markup");
    }
    let clamped = String::from_utf8(filer_thumbnails::svg_placeholder(ThumbKind::Other, u32::MAX))
        .expect("UTF-8");
    assert!(clamped.contains("width='1024'"), "hostile size clamped");
    let tiny = String::from_utf8(filer_thumbnails::svg_placeholder(ThumbKind::Other, 0))
        .expect("UTF-8");
    assert!(tiny.contains("width='1'"));
}

#[test]
fn thumb_key_is_deterministic_distinct_and_asset_safe() {
    let a = Path::new("/Volumes/Data/photo one.png");
    let b = Path::new("/Volumes/Data/photo two.png");
    let k0 = filer_thumbnails::thumb_key(a, 7);
    assert_eq!(k0, filer_thumbnails::thumb_key(a, 7), "stable across calls");
    assert_ne!(k0, filer_thumbnails::thumb_key(a, 8), "revision changes id");
    assert_ne!(k0, filer_thumbnails::thumb_key(b, 7), "path changes id");
    assert!(k0.chars().all(|c| c.is_ascii_hexdigit() || c == '-' || c == 't' || c == 'r'));
    assert!(AssetKey::new(k0.clone(), 0).is_ok(), "id fits AssetKey limits");
    assert_eq!(
        filer_thumbnails::thumb_key(a, u64::MAX),
        filer_thumbnails::thumb_key(a, MAX_SAFE_ASSET_REVISION),
        "revision capped at asset-safe maximum"
    );
}

#[test]
fn kind_detection_matches_extensions_case_insensitively() {
    assert_eq!(ThumbKind::from_path(Path::new("clip.MP4")), ThumbKind::Video);
    assert_eq!(ThumbKind::from_path(Path::new("pic.PNG")), ThumbKind::Image);
    assert_eq!(ThumbKind::from_path(Path::new("song.flac")), ThumbKind::Audio);
    assert_eq!(ThumbKind::from_path(Path::new("src/main.rs")), ThumbKind::Code);
    assert_eq!(ThumbKind::from_path(Path::new("archive.tar.gz")), ThumbKind::Archive);
    assert_eq!(ThumbKind::from_path(Path::new("notes.md")), ThumbKind::Document);
    assert_eq!(ThumbKind::from_path(Path::new("no-extension")), ThumbKind::Other);
}

#[test]
fn fill_thumb_store_inserts_real_images_and_placeholders() {
    let dir = TempDir::new("store");
    let first = dir.path().join("one.png");
    let second = dir.path().join("two.png");
    let video = dir.path().join("clip.mp4");
    let text = dir.path().join("readme.txt");
    write_png(&first, &gradient(40, 20));
    write_png(&second, &gradient(20, 40));
    std::fs::write(&video, b"not a video").expect("write video stub");
    std::fs::write(&text, b"hello").expect("write text stub");
    let paths = vec![first.clone(), second.clone(), video.clone(), text.clone()];

    let mut store = AssetStore::default();
    let spec = ThumbSpec::new(32, 70);
    assert_eq!(filer_thumbnails::fill_thumb_store(&paths, &mut store, &spec), 4);
    assert_eq!(
        filer_thumbnails::fill_thumb_store(&paths, &mut store, &spec),
        4,
        "re-fill replaces entries deterministically"
    );

    for image_path in [&first, &second] {
        let key = AssetKey::new(filer_thumbnails::thumb_key(image_path, 0), 0).unwrap();
        let data = store.get(&key).expect("image entry").as_ref().expect("ok data");
        assert_eq!(data.mime, AssetMime::Png);
        let (w, h) = decoded_dimensions(&data.bytes);
        assert!(w <= 32 && h <= 32);
    }
    for other in [&video, &text] {
        let key = AssetKey::new(filer_thumbnails::thumb_key(other, 0), 0).unwrap();
        let data = store.get(&key).expect("placeholder entry").as_ref().expect("ok data");
        assert_eq!(data.mime, AssetMime::Svg);
        let svg = std::str::from_utf8(&data.bytes).expect("svg is utf8");
        assert!(svg.contains("stroke='rgba(255,255,255,0.15)'"));
    }
}

#[test]
fn missing_paths_soft_fail_into_svg_placeholders() {
    let dir = TempDir::new("soft-fail");
    let paths = vec![dir.path().join("missing.png"), dir.path().join("gone.jpg")];
    let mut store = AssetStore::default();
    assert_eq!(
        filer_thumbnails::fill_thumb_store(&paths, &mut store, &ThumbSpec::default()),
        2,
        "decode errors fall back to placeholders instead of panicking"
    );
    for path in &paths {
        let key = AssetKey::new(filer_thumbnails::thumb_key(path, 0), 0).unwrap();
        let data = store.get(&key).expect("placeholder entry").as_ref().expect("ok data");
        assert_eq!(data.mime, AssetMime::Svg);
    }
}
