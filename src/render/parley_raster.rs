//! Shared Parley + Swash CPU glyph rasterization and Fontique helpers.

use parley::PositionedLayoutItem;
use swash::scale::{Render, ScaleContext, Source, StrikeWith, image::Content};
use swash::zeno::{Angle, Format, Transform, Vector};

const SWASH_SOURCES: &[Source] = &[
    Source::ColorOutline(0),
    Source::ColorBitmap(StrikeWith::BestFit),
    Source::Outline,
];

/// Seeds `font_cx` with the bundled `FiraMono-Medium.ttf` fallback font when
/// running on wasm32 or when the host has no system fonts.
pub(crate) fn seed_fallback_font_if_empty(font_cx: &mut parley::FontContext) {
    let is_empty = font_cx.collection.family_names().next().is_none();
    if cfg!(target_arch = "wasm32") || is_empty {
        font_cx.collection.register_fonts(
            include_bytes!("../../tests/fixtures/fonts/FiraMono-Medium.ttf")
                .to_vec()
                .into(),
            None,
        );
    }
}

/// Registers priority UI, CJK, and Emoji fallback families on `font_cx` so
/// Parley resolves mixed-script and emoji runs without scanning every system font.
pub(crate) fn configure_priority_fallbacks(font_cx: &mut parley::FontContext) -> &'static str {
    let ui_family = resolve_ui_font_family(font_cx);
    let config = crate::platform::font_fallback_config();
    let mut priority_families: Vec<&str> = vec![ui_family];
    priority_families.extend(config.families.iter().map(String::as_str));
    priority_families.extend([
        "Noto Sans CJK JP",
        "Noto Sans JP",
        "Hiragino Sans",
        "Yu Gothic UI",
        "Noto Sans",
        "Segoe UI",
    ]);
    match config.emoji_policy {
        crate::platform::EmojiFontPolicy::PreferMonochrome => {
            priority_families.extend(["Noto Sans Symbols 2", "Apple Symbols", "Segoe UI Symbol"]);
        }
        crate::platform::EmojiFontPolicy::PreferColor => {
            priority_families.extend(["Apple Color Emoji", "Noto Color Emoji", "Segoe UI Emoji"]);
        }
        crate::platform::EmojiFontPolicy::SystemDefault => {
            priority_families.extend([
                "Apple Color Emoji",
                "Noto Color Emoji",
                "Segoe UI Emoji",
                "Noto Sans Symbols 2",
            ]);
        }
    }
    priority_families.push("Fira Mono");
    let fallback_ids: Vec<_> = priority_families
        .iter()
        .filter_map(|name| font_cx.collection.family_id(name))
        .collect();
    if !fallback_ids.is_empty() {
        for script in [
            b"Latn", b"Hani", b"Kana", b"Hira", b"Hang", b"Arab", b"Hebr", b"Cyrl", b"Grek",
            b"Deva", b"Thai",
        ] {
            font_cx.collection.append_fallbacks(
                parley::fontique::FallbackKey::new(
                    parley::fontique::Script::from_bytes(*script),
                    None,
                ),
                fallback_ids.iter().copied(),
            );
        }
    }
    ui_family
}

/// Picks the best available Japanese-capable sans-serif family from a Fontique
/// collection.
pub(crate) fn resolve_ui_font_family(font_cx: &mut parley::FontContext) -> &'static str {
    #[cfg(target_os = "macos")]
    let candidates: &[&str] = &[
        "Hiragino Sans",
        "Hiragino Kaku Gothic ProN",
        "Noto Sans CJK JP",
        "Noto Sans",
    ];
    #[cfg(target_os = "windows")]
    let candidates: &[&str] = &[
        "Yu Gothic UI",
        "Meiryo",
        "Segoe UI",
        "Noto Sans CJK JP",
        "Noto Sans JP",
        "Noto Sans",
    ];
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let candidates: &[&str] = &[
        "Noto Sans CJK JP",
        "Noto Sans JP",
        "Noto Sans",
        "Yu Gothic UI",
    ];

    for candidate in candidates {
        if font_cx
            .collection
            .family_names()
            .any(|name| name.eq_ignore_ascii_case(candidate))
        {
            return candidate;
        }
    }
    crate::widgets::DEFAULT_UI_FONT_FAMILY
}

/// Lists up to 256 deduplicated, alphabetically sorted font family names from
/// Fontique.
pub(crate) fn font_picker_families(font_cx: &mut parley::FontContext) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut families = Vec::new();
    for name in font_cx.collection.family_names() {
        let key = name.to_lowercase();
        if seen.insert(key) {
            families.push(name.to_owned());
        }
        if families.len() >= 256 {
            break;
        }
    }
    families.sort_by_key(|family| family.to_lowercase());
    families
}

/// Rasterizes a single Parley `GlyphRun` through `swash`, invoking `emit` for
/// every inked pixel `(px_x, px_y, [r, g, b, a])` in layout coordinates
/// shifted by `(-scroll_x, -scroll_y)`.
pub(crate) fn rasterize_glyph_run<F>(
    glyph_run: &parley::GlyphRun<'_, [u8; 4]>,
    scale_cx: &mut ScaleContext,
    scroll_x: f32,
    scroll_y: f32,
    mut emit: F,
) where
    F: FnMut(i32, i32, [u8; 4]),
{
    let run = glyph_run.run();
    let font = run.font();
    let Some(font_ref) = swash::FontRef::from_index(font.data.as_ref(), font.index as usize) else {
        return;
    };
    let font_size = run.font_size();
    if !font_size.is_finite() || font_size <= 0.0 {
        return;
    }
    let scroll_x = if scroll_x.is_finite() { scroll_x } else { 0.0 };
    let scroll_y = if scroll_y.is_finite() { scroll_y } else { 0.0 };
    let synthesis = run.synthesis();
    let normalized_coords = run.normalized_coords();
    let [brush_r, brush_g, brush_b, brush_a] = glyph_run.style().brush;
    let embolden = if synthesis.embolden() {
        font_size * 0.02
    } else {
        0.0
    };
    let skew_transform = if synthesis.skew().is_some() {
        Some(Transform::skew(Angle::from_degrees(14.0), Angle::ZERO))
    } else {
        None
    };

    let hint = crate::font::font_hinting_mode()
        .resolve_for_platform(crate::platform::DesktopPlatform::current())
        .is_hinted();
    let mut scaler = scale_cx
        .builder(font_ref)
        .size(font_size)
        .hint(hint)
        .normalized_coords(normalized_coords.iter().map(|c| c.to_bits()))
        .build();

    for glyph in glyph_run.positioned_glyphs() {
        let gx = glyph.x - scroll_x;
        let gy = glyph.y - scroll_y;
        if !gx.is_finite() || !gy.is_finite() {
            continue;
        }
        let floor_x = gx.floor();
        let floor_y = gy.floor();
        let sub_x = gx - floor_x;
        let sub_y = gy - floor_y;

        let mut render = Render::new(SWASH_SOURCES);
        render
            .format(Format::Alpha)
            .offset(Vector::new(sub_x, sub_y))
            .default_color([brush_r, brush_g, brush_b, brush_a]);
        if embolden > 0.0 {
            render.embolden(embolden);
        }
        if let Some(transform) = skew_transform {
            render.transform(Some(transform));
        }

        let Some(image) = render.render(&mut scaler, glyph.id as u16) else {
            continue;
        };
        let w = image.placement.width as i32;
        let h = image.placement.height as i32;
        if w <= 0 || h <= 0 {
            continue;
        }
        let Some((origin_x, origin_y)) =
            glyph_origin(floor_x, floor_y, image.placement.left, image.placement.top)
        else {
            continue;
        };
        let pixels = (w as usize).saturating_mul(h as usize);
        let channel_count = match image.content {
            Content::Mask => 1usize,
            Content::Color => 4usize,
            Content::SubpixelMask => 3usize,
        };
        if image.data.len() < pixels.saturating_mul(channel_count) {
            continue;
        }
        let emit_at = |emit: &mut F, col: i32, row: i32, rgba: [u8; 4]| {
            if let (Some(px), Some(py)) = (origin_x.checked_add(col), origin_y.checked_add(row)) {
                emit(px, py, rgba);
            }
        };

        match image.content {
            Content::Mask => {
                for row in 0..h {
                    for col in 0..w {
                        let mask_a = image.data[row as usize * w as usize + col as usize];
                        if mask_a == 0 {
                            continue;
                        }
                        let a = ((u16::from(brush_a) * u16::from(mask_a) + 127) / 255) as u8;
                        if a > 0 {
                            emit_at(&mut emit, col, row, [brush_r, brush_g, brush_b, a]);
                        }
                    }
                }
            }
            Content::Color => {
                for row in 0..h {
                    for col in 0..w {
                        let idx = (row as usize * w as usize + col as usize) * 4;
                        let r = image.data[idx];
                        let g = image.data[idx + 1];
                        let b = image.data[idx + 2];
                        let a = image.data[idx + 3];
                        if a > 0 {
                            let scaled_a = ((u16::from(brush_a) * u16::from(a) + 127) / 255) as u8;
                            if scaled_a > 0 {
                                emit_at(&mut emit, col, row, [r, g, b, scaled_a]);
                            }
                        }
                    }
                }
            }
            Content::SubpixelMask => {
                for row in 0..h {
                    for col in 0..w {
                        let idx = (row as usize * w as usize + col as usize) * 3;
                        let mask_a = ((u16::from(image.data[idx])
                            + u16::from(image.data[idx + 1])
                            + u16::from(image.data[idx + 2]))
                            / 3) as u8;
                        if mask_a == 0 {
                            continue;
                        }
                        let a = ((u16::from(brush_a) * u16::from(mask_a) + 127) / 255) as u8;
                        if a > 0 {
                            emit_at(&mut emit, col, row, [brush_r, brush_g, brush_b, a]);
                        }
                    }
                }
            }
        }
    }
}

/// Converts a glyph's floor-snapped origin and swash placement offsets into
/// absolute pixel coordinates, failing closed when the inputs are non-finite
/// or would overflow `i32`.
fn glyph_origin(floor_x: f32, floor_y: f32, left: i32, top: i32) -> Option<(i32, i32)> {
    if !floor_x.is_finite() || !floor_y.is_finite() {
        return None;
    }
    let origin_x = (floor_x as i32).checked_add(left)?;
    let origin_y = (floor_y as i32).checked_sub(top)?;
    Some((origin_x, origin_y))
}

/// Iterates every inked pixel of `layout` in layout coordinates shifted by
/// `(-scroll_x, -scroll_y)`.
pub(crate) fn for_each_layout_pixel<F>(
    layout: &parley::Layout<[u8; 4]>,
    scale_cx: &mut ScaleContext,
    scroll_x: f32,
    scroll_y: f32,
    max_lines: Option<usize>,
    mut emit: F,
) where
    F: FnMut(i32, i32, [u8; 4]),
{
    for (line_idx, line) in layout.lines().enumerate() {
        if max_lines.is_some_and(|limit| line_idx >= limit) {
            break;
        }
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(glyph_run) = item {
                rasterize_glyph_run(&glyph_run, scale_cx, scroll_x, scroll_y, &mut emit);
            }
        }
    }
}

/// Rasterizes a `parley::Layout<[u8; 4]>` into a straight-alpha RGBA8 pixel
/// buffer of dimensions `width x height`.
pub(crate) fn rasterize_layout_rgba(
    layout: &parley::Layout<[u8; 4]>,
    scale_cx: &mut ScaleContext,
    width: u32,
    height: u32,
    scroll_x: f32,
    scroll_y: f32,
    max_lines: Option<usize>,
) -> Option<Vec<u8>> {
    let byte_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|p| p.checked_mul(4))?;
    let mut pixels = vec![0u8; byte_len];
    for_each_layout_pixel(
        layout,
        scale_cx,
        scroll_x,
        scroll_y,
        max_lines,
        |px, py, [r, g, b, a]| {
            if px < 0 || py < 0 {
                return;
            }
            let px = px as usize;
            let py = py as usize;
            if px >= width as usize || py >= height as usize {
                return;
            }
            let offset = (py * width as usize + px) * 4;
            if a >= pixels[offset + 3] {
                pixels[offset..offset + 4].copy_from_slice(&[r, g, b, a]);
            }
        },
    );
    Some(pixels)
}

#[cfg(test)]
mod tests {
    use super::glyph_origin;

    #[test]
    fn glyph_origin_rejects_non_finite_and_overflowing_positions() {
        assert_eq!(glyph_origin(10.0, 20.0, -2, 5), Some((8, 15)));
        assert_eq!(glyph_origin(f32::NAN, 0.0, 0, 0), None);
        assert_eq!(glyph_origin(0.0, f32::INFINITY, 0, 0), None);
        assert_eq!(glyph_origin(i32::MAX as f32, 0.0, 1, 0), None);
        assert_eq!(glyph_origin(0.0, i32::MIN as f32, 0, 1), None);
    }
}
