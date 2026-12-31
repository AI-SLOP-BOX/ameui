//! Safe, bounded SVG rasterization for the retained Vello image pipeline.

use std::collections::HashMap;
use std::sync::Arc;

use vello::Scene;
use vello::peniko::ImageData;
#[cfg(feature = "svg")]
use vello::peniko::{Blob, ImageAlphaType, ImageFormat};

#[path = "svg/vello_vector.rs"]
#[cfg(feature = "svg")]
mod vello_vector;

/// Result of preparing an SVG for rendering: either a cached GPU vector
/// `vello::Scene` in logical coordinates, or a CPU-rasterized fallback image.
#[derive(Clone)]
pub enum SvgVectorOrRaster {
    Vector(Arc<Scene>),
    Raster(ImageData),
}

#[cfg(feature = "svg")]
const MAX_VECTOR_CACHE_ENTRIES: usize = 512;

use crate::image::ImageCache;
use crate::view::ImageFit;

#[cfg(all(test, feature = "svg"))]
use crate::memory_budget::Budget;

/// REQ-458: binds the two duotone tokens in SVG markup to concrete hex colors.
///
/// This is a pure source rewrite: no renderer, state, or GPU involvement.
/// Only valid `#RRGGBB` colors are substituted, and only whole identifier
/// tokens are replaced, so unrelated markup such as `data-my-currentColor`
/// or `secondaryColorHint` is left untouched. An invalid color leaves its
/// token in place (usvg then resolves `currentColor` to its default).
pub fn bind_svg_colors(source: &str, primary: Option<&str>, secondary: Option<&str>) -> String {
    let mut bound = source.to_owned();
    if let Some(primary) = primary.filter(|color| is_hex_color(color)) {
        bound = replace_color_token(&bound, "currentColor", primary);
    }
    if let Some(secondary) = secondary.filter(|color| is_hex_color(color)) {
        bound = replace_color_token(&bound, "secondaryColor", secondary);
    }
    bound
}

fn is_hex_color(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_token_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

fn replace_color_token(source: &str, token: &str, color: &str) -> String {
    if token.is_empty() {
        return source.to_owned();
    }
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    let mut carried_token_char = false;
    while let Some(index) = rest.find(token) {
        let end = index + token.len();
        let starts_token = if index == 0 {
            carried_token_char
        } else {
            rest.as_bytes()[..index]
                .last()
                .is_some_and(|byte| is_token_char(*byte))
        };
        let ends_token = rest.as_bytes()[end..]
            .first()
            .is_some_and(|byte| is_token_char(*byte));
        if starts_token || ends_token {
            // Part of a longer identifier: keep the original bytes.
            out.push_str(&rest[..end]);
            carried_token_char = true;
        } else {
            out.push_str(&rest[..index]);
            out.push_str(color);
            carried_token_char = false;
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Rasterizes SVG documents into shareable Vello image resources.
///
/// This first implementation intentionally accepts SVG markup only. External file
/// references are disabled; embedded `data:` images are handled by usvg/resvg.
type SvgCacheKey = (u64, u32, u32, ImageFit);
type VectorSceneCacheEntry = Option<(Arc<str>, Arc<Scene>)>;

pub struct SvgRasterizer {
    cache: ImageCache<SvgCacheKey>,
    vector_cache: HashMap<SvgCacheKey, VectorSceneCacheEntry>,
    #[cfg(feature = "svg")]
    fontdb: Arc<resvg::usvg::fontdb::Database>,
    #[cfg(feature = "svg")]
    preferred_font_family: &'static str,
}

#[cfg(feature = "svg")]
fn shared_svg_fontdb() -> (Arc<resvg::usvg::fontdb::Database>, &'static str) {
    static SHARED: std::sync::OnceLock<(Arc<resvg::usvg::fontdb::Database>, &'static str)> =
        std::sync::OnceLock::new();
    let (db, preferred) = SHARED.get_or_init(|| {
        let mut fontdb = resvg::usvg::fontdb::Database::new();
        fontdb.load_system_fonts();
        let preferred = crate::widgets::resolve_ui_font_family_in_usvg(&fontdb);
        fontdb.set_sans_serif_family(preferred);
        (Arc::new(fontdb), preferred)
    });
    (Arc::clone(db), *preferred)
}

#[cfg_attr(not(feature = "svg"), allow(clippy::derivable_impls))]
impl Default for SvgRasterizer {
    fn default() -> Self {
        #[cfg(feature = "svg")]
        let (fontdb, preferred_font_family) = shared_svg_fontdb();
        Self {
            cache: ImageCache::default(),
            vector_cache: HashMap::new(),
            #[cfg(feature = "svg")]
            fontdb,
            #[cfg(feature = "svg")]
            preferred_font_family,
        }
    }
}

impl SvgRasterizer {
    pub(crate) fn cache_stats(&self) -> (usize, usize) {
        self.cache.stats()
    }

    /// REQ-507 test seam: inject a small byte budget so raster eviction can be
    /// pinned without allocating tens of megabytes of pixmaps.
    #[cfg(all(test, feature = "svg"))]
    fn with_cache_budget(budget: Budget) -> Self {
        let mut rasterizer = Self::default();
        rasterizer.cache.set_budget(budget);
        rasterizer
    }

    #[cfg(all(test, feature = "svg"))]
    fn raster_cached(&self, source: &str, width: u32, height: u32, fit: ImageFit) -> bool {
        let key = (crate::image::source_fingerprint(source), width, height, fit);
        self.cache.contains_source(&key, source)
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

        #[cfg(not(feature = "svg"))]
        {
            let _ = (key, fit);
            Err("SVG rasterization requires the `svg` Cargo feature".to_owned())
        }
        #[cfg(feature = "svg")]
        {
            let options = resvg::usvg::Options {
                // Use the resolved family actually present in fontdb so macOS,
                // Windows, and Linux fallbacks are honored by usvg text shaping.
                font_family: self.preferred_font_family.to_owned(),
                ..Default::default()
            };
            let db = self.fontdb.clone();
            let font_resolver = resvg::usvg::FontdbResolver::new(move || db);
            let resolvers = resvg::usvg::Resolvers {
                image_href: resvg::usvg::ImageHrefResolver {
                    resolve_data: resvg::usvg::ImageHrefResolver::default_data_resolver(),
                    resolve_string: Box::new(|_, _, _| None),
                },
                font: &font_resolver,
            };
            let tree = resvg::usvg::Tree::from_str(source, &options, &resolvers)
                .map_err(|error| format!("invalid SVG: {error:?}"))?;
            validate_embedded_images(&tree)?;
            let size = tree.size();
            if !size.width().is_finite()
                || !size.height().is_finite()
                || size.width() <= 0.0
                || size.height() <= 0.0
            {
                return Err(
                    "SVG logical dimensions must be finite and greater than zero".to_owned(),
                );
            }
            let sx = width as f32 / size.width();
            let sy = height as f32 / size.height();
            if !sx.is_finite() || !sy.is_finite() || sx <= 0.0 || sy <= 0.0 {
                return Err("SVG logical dimensions are too small to rasterize".to_owned());
            }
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

    /// REQ-458: rasterize markup after binding the dynamic duotone tokens.
    ///
    /// The bound markup becomes the cache source, so two different primary
    /// colors can never share a cached raster.
    pub fn rasterize_tinted(
        &mut self,
        source: &str,
        width: u32,
        height: u32,
        fit: ImageFit,
        primary: Option<&str>,
        secondary: Option<&str>,
    ) -> Result<ImageData, String> {
        let bound = bind_svg_colors(source, primary, secondary);
        self.rasterize(&bound, width, height, fit)
    }

    /// REQ-710: prefers GPU vector drawing via `vello::Scene` for simple
    /// solid-fill/stroke SVGs (cached by logical size + fit + source), and
    /// falls back to `resvg` CPU rasterization when filters, masks, clips,
    /// gradients, patterns, text, or embedded images are present.
    #[allow(clippy::too_many_arguments)]
    pub fn render_vector_or_raster(
        &mut self,
        source: &str,
        draw_w: f32,
        draw_h: f32,
        scale_factor: f32,
        fit: ImageFit,
        primary: Option<&str>,
        secondary: Option<&str>,
    ) -> Result<SvgVectorOrRaster, String> {
        let bound = bind_svg_colors(source, primary, secondary);
        crate::cap_policy::validate_svg_source_len(bound.len())?;
        if !draw_w.is_finite()
            || !draw_h.is_finite()
            || !scale_factor.is_finite()
            || draw_w <= 0.0
            || draw_h <= 0.0
            || scale_factor <= 0.0
        {
            return Err(
                "SVG render dimensions and scale_factor must be finite and positive".to_owned(),
            );
        }
        let scaled_w = (draw_w * scale_factor).ceil();
        let scaled_h = (draw_h * scale_factor).ceil();
        if !scaled_w.is_finite()
            || !scaled_h.is_finite()
            || scaled_w > u32::MAX as f32
            || scaled_h > u32::MAX as f32
        {
            return Err("SVG render dimensions overflow u32".to_owned());
        }
        let (pixel_width, pixel_height) = crate::memory_budget::capped_decode_size(
            ((scaled_w as u32).max(1), (scaled_h as u32).max(1)),
            crate::cap_policy::MAX_SVG_DIMENSION,
            crate::cap_policy::MAX_SVG_PIXELS,
        );

        let vkey = (
            crate::image::source_fingerprint(&bound),
            draw_w.to_bits(),
            draw_h.to_bits(),
            fit,
        );
        if let Some(cached) = self.vector_cache.get(&vkey) {
            match cached {
                Some((cached_src, scene)) if cached_src.as_ref() == bound => {
                    return Ok(SvgVectorOrRaster::Vector(Arc::clone(scene)));
                }
                None => {
                    let image = self.rasterize(&bound, pixel_width, pixel_height, fit)?;
                    return Ok(SvgVectorOrRaster::Raster(image));
                }
                Some(_) => {}
            }
        }

        #[cfg(not(feature = "svg"))]
        {
            Err("SVG rendering requires the `svg` Cargo feature".to_owned())
        }
        #[cfg(feature = "svg")]
        {
            let options = resvg::usvg::Options {
                font_family: self.preferred_font_family.to_owned(),
                ..Default::default()
            };
            let db = self.fontdb.clone();
            let font_resolver = resvg::usvg::FontdbResolver::new(move || db);
            let resolvers = resvg::usvg::Resolvers {
                image_href: resvg::usvg::ImageHrefResolver {
                    resolve_data: resvg::usvg::ImageHrefResolver::default_data_resolver(),
                    resolve_string: Box::new(|_, _, _| None),
                },
                font: &font_resolver,
            };
            let tree = resvg::usvg::Tree::from_str(&bound, &options, &resolvers)
                .map_err(|error| format!("invalid SVG: {error:?}"))?;

            if let Some(scene) = vello_vector::try_build_vector_scene(&tree, draw_w, draw_h, fit) {
                if self.vector_cache.len() >= MAX_VECTOR_CACHE_ENTRIES {
                    self.vector_cache.clear();
                }
                let scene = Arc::new(scene);
                self.vector_cache
                    .insert(vkey, Some((Arc::from(bound), Arc::clone(&scene))));
                return Ok(SvgVectorOrRaster::Vector(scene));
            }

            if self.vector_cache.len() >= MAX_VECTOR_CACHE_ENTRIES {
                self.vector_cache.clear();
            }
            self.vector_cache.insert(vkey, None);
            let image = self.rasterize(&bound, pixel_width, pixel_height, fit)?;
            Ok(SvgVectorOrRaster::Raster(image))
        }
    }
}

#[cfg(feature = "svg")]
fn validate_embedded_images(tree: &resvg::usvg::Tree) -> Result<(), String> {
    fn visit_group(group: &resvg::usvg::Group) -> Result<(), String> {
        for node in group.children() {
            match node {
                resvg::usvg::Node::Group(sub) => visit_group(sub)?,
                resvg::usvg::Node::Image(image) => {
                    if let resvg::usvg::ImageKind::SVG(sub) = image.kind() {
                        visit_tree(sub)?;
                    }
                    let size = image.size();
                    let width = size.width();
                    let height = size.height();
                    if !width.is_finite()
                        || !height.is_finite()
                        || width <= 0.0
                        || height <= 0.0
                        || width > crate::image::MAX_DIMENSION as f32
                        || height > crate::image::MAX_DIMENSION as f32
                        || f64::from(width) * f64::from(height) > crate::image::MAX_PIXELS as f64
                    {
                        return Err(
                            "SVG embedded image exceeds the 4096 pixel / 16 megapixel limit"
                                .to_owned(),
                        );
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn visit_tree(tree: &resvg::usvg::Tree) -> Result<(), String> {
        visit_group(tree.root())?;
        for pattern in tree.patterns() {
            visit_group(pattern.root())?;
        }
        for clip_path in tree.clip_paths() {
            visit_group(clip_path.root())?;
        }
        for mask in tree.masks() {
            visit_group(mask.root())?;
        }
        Ok(())
    }
    visit_tree(tree)
}

#[cfg(feature = "svg")]
fn pixel_bytes(width: u32, height: u32) -> Result<usize, String> {
    width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .and_then(|bytes| usize::try_from(bytes).ok())
        .ok_or_else(|| "SVG raster byte size overflow".to_owned())
}

#[cfg(all(test, feature = "svg"))]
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
            .expect_err("dimension cap must reject an oversized side");
        assert!(
            over_side.contains(&crate::cap_policy::MAX_SVG_DIMENSION.to_string()),
            "{over_side}"
        );

        let over_area = rasterizer
            .rasterize(SVG, 5_000, 5_000, ImageFit::Fill)
            .expect_err("pixel-area cap must reject an oversized raster");
        assert!(over_area.contains("pixel"), "{over_area}");

        assert_eq!(
            rasterizer.cache_stats().0,
            0,
            "rejected rasters must never enter the image cache"
        );
    }

    /// REQ-458: the pure rewrite substitutes only whole, valid color tokens.
    #[test]
    fn bind_svg_colors_rewrites_only_valid_duotone_tokens() {
        const MARKUP: &str = r##"<svg fill="currentColor" stroke="secondaryColor" data-note="my-currentColor"><text>secondaryColorHint</text></svg>"##;
        let bound = bind_svg_colors(MARKUP, Some("#123456"), Some("#abcdef"));
        assert!(bound.contains("fill=\"#123456\""), "{bound}");
        assert!(bound.contains("stroke=\"#abcdef\""), "{bound}");
        assert!(bound.contains("data-note=\"my-currentColor\""), "{bound}");
        assert!(bound.contains("secondaryColorHint"), "{bound}");
        assert_eq!(bind_svg_colors(MARKUP, None, None), MARKUP);
        assert_eq!(
            bind_svg_colors(MARKUP, Some("red"), Some("#GGHHII")),
            MARKUP
        );
    }

    /// A longer identifier that happens to contain two adjacent token copies
    /// (`xcurrentColorcurrentColor`) must stay untouched: the second token is
    /// still part of the same identifier, not a standalone token.
    #[test]
    fn bind_svg_colors_keeps_concatenated_token_identifiers_intact() {
        const MARKUP: &str =
            r##"<svg data-a="xcurrentColorcurrentColor" data-b="secondaryColorsecondaryColor"/>"##;
        assert_eq!(
            bind_svg_colors(MARKUP, Some("#123456"), Some("#abcdef")),
            MARKUP
        );
        let standalone = r##"<svg fill="currentColor currentColor"/>"##;
        assert_eq!(
            bind_svg_colors(standalone, Some("#123456"), None),
            r##"<svg fill="#123456 #123456"/>"##
        );
        let mixed = r##"<svg fill="xcurrentColor currentColor"/>"##;
        assert_eq!(
            bind_svg_colors(mixed, Some("#123456"), None),
            r##"<svg fill="xcurrentColor #123456"/>"##
        );
    }

    /// A raster fallback whose display box exceeds the SVG raster caps must be
    /// clamped to a legal raster size instead of failing the whole paint.
    #[test]
    fn oversized_raster_fallback_is_clamped_instead_of_failing() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><linearGradient id="g"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient></defs><rect width="24" height="24" fill="url(#g)"/></svg>"##;
        let mut rasterizer = SvgRasterizer::default();
        let rendered = rasterizer
            .render_vector_or_raster(svg, 5000.0, 10.0, 2.0, ImageFit::Fill, None, None)
            .expect("oversized raster fallback must render at a capped size");
        let SvgVectorOrRaster::Raster(image) = rendered else {
            panic!("gradient SVG must take the raster fallback");
        };
        assert!(image.width <= crate::cap_policy::MAX_SVG_DIMENSION);
        assert!(image.height <= crate::cap_policy::MAX_SVG_DIMENSION);
        assert!(
            u64::from(image.width) * u64::from(image.height)
                <= crate::cap_policy::MAX_SVG_PIXELS
        );
        assert_eq!(image.data.len(), (image.width * image.height * 4) as usize);
    }

    /// REQ-458 pin: changing `primary` must repaint the rasterized SVG fill.
    /// If the tint rewrite is removed, both rasters use usvg's default black
    /// `currentColor`, so the red/blue pixel assertions below fail.
    #[test]
    fn primary_color_change_repaints_rasterized_svg_fill() {
        const DUOTONE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><rect width="1" height="0.5" fill="secondaryColor"/><rect y="0.5" width="1" height="0.5" fill="currentColor"/></svg>"##;
        let mut rasterizer = SvgRasterizer::default();
        let red = rasterizer
            .rasterize_tinted(
                DUOTONE,
                4,
                4,
                ImageFit::Fill,
                Some("#ff0000"),
                Some("#00ff00"),
            )
            .expect("red-primary raster must succeed");
        let blue = rasterizer
            .rasterize_tinted(
                DUOTONE,
                4,
                4,
                ImageFit::Fill,
                Some("#0000ff"),
                Some("#00ff00"),
            )
            .expect("blue-primary raster must succeed");

        let bottom_center = |image: &ImageData| {
            let pixels = image.data.as_ref();
            let offset =
                ((image.height as usize - 1) * image.width as usize + image.width as usize / 2) * 4;
            [
                pixels[offset],
                pixels[offset + 1],
                pixels[offset + 2],
                pixels[offset + 3],
            ]
        };
        assert_eq!(
            bottom_center(&red),
            [255, 0, 0, 255],
            "primary tint must paint the bottom rect red"
        );
        assert_eq!(
            bottom_center(&blue),
            [0, 0, 255, 255],
            "changing primary must repaint that same rect blue"
        );
        assert_ne!(
            red.data.as_ref(),
            blue.data.as_ref(),
            "primary is part of the raster cache key"
        );
    }

    /// REQ-458 end-to-end pin: a changed `.ame` `primary` binding must reach the
    /// rasterizer. Dropping the parser option, lowering, or view propagation
    /// leaves the token unbound, so the second pixel is black and this fails.
    #[test]
    fn primary_binding_change_repaints_rasterized_svg_fill() {
        let source = r##"
app DuotonePin {
  window { title: "Duotone" size: 32, 32 min_size: 32, 32 }
  bind tint: String = "#ff0000";
  view { Svg("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'><rect width='1' height='1' fill='currentColor'/></svg>", 4, 4, primary: tint) }
}
"##;
        let mut runtime =
            crate::lang::compile("duotone.ame", source).expect("valid duotone source");
        let painted_pixel = |runtime: &crate::lang::AmeRuntime| -> [u8; 4] {
            let tree = runtime.view_tree().expect("view tree builds");
            let crate::view::ViewKind::Svg {
                source, primary, ..
            } = tree.root.kind
            else {
                panic!("root must be the Svg leaf");
            };
            let image = SvgRasterizer::default()
                .rasterize_tinted(&source, 4, 4, ImageFit::Fill, primary.as_deref(), None)
                .expect("tinted raster must succeed");
            let pixels = image.data.as_ref();
            [pixels[0], pixels[1], pixels[2], pixels[3]]
        };
        assert_eq!(painted_pixel(&runtime), [255, 0, 0, 255]);
        runtime
            .set_binding("tint", crate::lang::Value::String("#0000ff".to_owned()))
            .expect("tint binding accepts a String");
        assert_eq!(painted_pixel(&runtime), [0, 0, 255, 255]);
    }

    /// REQ-507 pin: the SVG raster cache shares the byte-budgeted LRU. Once a
    /// fourth raster would exceed the cap, the least recently used entry must
    /// be dropped — not the newest one and not an arbitrarily chosen entry.
    /// All four sources have the same length so every raster costs the same.
    #[test]
    fn svg_raster_cache_evicts_least_recently_used_on_byte_cap() {
        const SIDE: u32 = 100;
        let source = |color: &str| {
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><rect width="1" height="1" fill="{color}"/></svg>"##
            )
        };
        let a = source("#ff0000");
        let b = source("#00ff00");
        let c = source("#0000ff");
        let d = source("#ffff00");
        let per_raster = crate::image::pixel_bytes(SIDE, SIDE).unwrap() + a.len();

        let mut rasterizer = SvgRasterizer::with_cache_budget(Budget {
            max_bytes: per_raster * 3 + 4,
            max_entries: 32,
        });
        for uri in [&a, &b, &c] {
            rasterizer
                .rasterize(uri, SIDE, SIDE, ImageFit::Fill)
                .unwrap();
        }
        // Re-requesting `a` makes it the most recently used resident; `b` is
        // now the oldest and must be the one evicted by `d`.
        rasterizer
            .rasterize(&a, SIDE, SIDE, ImageFit::Fill)
            .unwrap();
        rasterizer
            .rasterize(&d, SIDE, SIDE, ImageFit::Fill)
            .unwrap();

        assert!(
            rasterizer.raster_cached(&a, SIDE, SIDE, ImageFit::Fill),
            "recently used raster is retained"
        );
        assert!(
            !rasterizer.raster_cached(&b, SIDE, SIDE, ImageFit::Fill),
            "least recently used raster is evicted"
        );
        assert!(rasterizer.raster_cached(&c, SIDE, SIDE, ImageFit::Fill));
        assert!(rasterizer.raster_cached(&d, SIDE, SIDE, ImageFit::Fill));
        assert!(rasterizer.cache_stats().1 <= per_raster * 3 + 4);
    }

    #[test]
    fn simple_svg_uses_vello_vector_fast_path_and_caches_by_size() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 12h16" stroke="currentColor" stroke-width="2" fill="none"/></svg>"##;
        let mut rasterizer = SvgRasterizer::default();
        let first = rasterizer
            .render_vector_or_raster(
                svg,
                24.0,
                24.0,
                2.0,
                ImageFit::Contain,
                Some("#ffffff"),
                None,
            )
            .expect("simple svg succeeds");
        assert!(matches!(first, SvgVectorOrRaster::Vector(_)));
        let second = rasterizer
            .render_vector_or_raster(
                svg,
                24.0,
                24.0,
                2.0,
                ImageFit::Contain,
                Some("#ffffff"),
                None,
            )
            .expect("cached simple svg succeeds");
        if let (SvgVectorOrRaster::Vector(a), SvgVectorOrRaster::Vector(b)) = (first, second) {
            assert!(
                Arc::ptr_eq(&a, &b),
                "vector scene must be reused from cache"
            );
        } else {
            panic!("expected cached vector scene");
        }
    }

    #[test]
    fn complex_svg_with_gradient_falls_back_to_raster() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><linearGradient id="g"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient></defs><rect width="24" height="24" fill="url(#g)"/></svg>"##;
        let mut rasterizer = SvgRasterizer::default();
        let rendered = rasterizer
            .render_vector_or_raster(svg, 24.0, 24.0, 2.0, ImageFit::Contain, None, None)
            .expect("gradient svg falls back cleanly");
        assert!(matches!(rendered, SvgVectorOrRaster::Raster(_)));
    }

    #[test]
    fn embedded_raster_images_are_bounded_before_decode() {
        use base64::Engine as _;
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            4,
            2,
            image::Rgba([255, 0, 0, 255]),
        ))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encode png fixture");
        let valid = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 2"><image width="4" height="2" href="data:image/png;base64,{}"/></svg>"##,
            base64::engine::general_purpose::STANDARD.encode(&png)
        );
        SvgRasterizer::default()
            .rasterize(&valid, 8, 8, ImageFit::Contain)
            .expect("bounded embedded image rasterizes");

        png[16..20].copy_from_slice(&5000u32.to_be_bytes());
        png[20..24].copy_from_slice(&1u32.to_be_bytes());
        let oversized = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 2"><image width="4" height="2" href="data:image/png;base64,{}"/></svg>"##,
            base64::engine::general_purpose::STANDARD.encode(&png)
        );
        let mut rasterizer = SvgRasterizer::default();
        let error = rasterizer
            .rasterize(&oversized, 8, 8, ImageFit::Contain)
            .expect_err("oversized embedded raster must be rejected before decoding");
        assert!(error.contains("embedded image"), "{error}");
        assert_eq!(rasterizer.cache_stats().0, 0);
    }

    #[test]
    fn tiny_logical_svg_size_cannot_produce_a_non_finite_scale() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1e-40" height="1e-40" viewBox="0 0 1 1"><rect width="1" height="1" fill="#ff0000"/></svg>"##;
        let mut rasterizer = SvgRasterizer::default();
        let error = rasterizer
            .rasterize(svg, 32, 32, ImageFit::Fill)
            .expect_err("an underflowing scale must be rejected");
        assert!(error.contains("too small"), "{error}");
    }

    #[test]
    fn render_vector_or_raster_rejects_non_finite_or_non_positive_inputs() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24"/></svg>"##;
        let mut rasterizer = SvgRasterizer::default();
        for (w, h, scale) in [
            (f32::NAN, 24.0, 1.0),
            (24.0, f32::INFINITY, 1.0),
            (24.0, 24.0, f32::NAN),
            (0.0, 24.0, 1.0),
            (24.0, -4.0, 1.0),
            (24.0, 24.0, 0.0),
            (24.0, 24.0, -1.0),
            (f32::MAX, 24.0, 2.0),
        ] {
            assert!(
                rasterizer
                    .render_vector_or_raster(svg, w, h, scale, ImageFit::Contain, None, None)
                    .is_err(),
                "expected error for ({w}, {h}, {scale})"
            );
        }
    }
}
