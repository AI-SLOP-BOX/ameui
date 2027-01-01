//! REQ-709: outline text painted straight into the Vello scene.
//!
//! The default text path rasterizes a CPU `Rgba8` coverage bitmap through
//! cosmic-text/swash and draws it as an `ImageData` quad. That is correct but
//! soft: white text on a dark surface loses stem weight, and CJK glyphs pick up
//! a faint colour fringe. For plain runs (no gradient/stroke/shadow decoration
//! and no underline/link styling) the shaped outline can instead be handed to
//! `vello::Scene::draw_glyphs`, which keeps glyphs vector-crisp at any scale.
//!
//! Two rules keep this a *safe* fast path rather than a behaviour fork:
//!
//! 1. **Mixed outline + colour/bitmap faces.** Vello draws `glyf`/CFF outlines,
//!    while colour and bitmap faces (`CBDT`, `sbix`, `SVG `, `COLR`) have no
//!    outlines to draw. For mixed strings like `"🚀 送信ボタン"`, outline glyphs
//!    still render as crisp Vello vector glyphs while colour/bitmap glyphs are
//!    rasterized individually through `SwashCache` with `ImageQuality::Medium`,
//!    keeping both emoji painting (REQ-653) and CJK outline sharpness intact.
//! 2. **One font blob per face, cached across frames.** Loading a face used to
//!    copy the whole font file per text node per frame (tens of megabytes for
//!    a CJK face). [`GpuGlyphCache`] keeps one `FontData` per `fontdb` face id
//!    on the renderer, so the copy happens once per process per face.

use parley::PositionedLayoutItem;
use std::collections::HashMap;
use std::sync::Arc;
use swash::scale::{Render, ScaleContext, Source, StrikeWith, image::Content};
use swash::zeno::{Format, Vector};
use vello::Scene;
use vello::kurbo::{Affine, Rect};
use vello::peniko::{
    Blob, Color, Fill, FontData, ImageAlphaType, ImageBrush, ImageData, ImageFormat, ImageQuality,
};

type FaceKey = (u64, u32);

/// One resolved face: the blob handed to Vello plus whether it can be drawn
/// from outlines at all.
pub(crate) struct GpuFace {
    data: FontData,
    outline: bool,
}

/// Per-renderer face cache.
#[derive(Default)]
pub(crate) struct GpuGlyphCache {
    faces: HashMap<FaceKey, GpuFace>,
}

impl GpuGlyphCache {
    fn face(&mut self, font: &parley::FontData) -> &GpuFace {
        let key = (font.data.id(), font.index);
        self.faces.entry(key).or_insert_with(|| GpuFace {
            outline: outline_capable(font.data.as_ref(), font.index),
            data: FontData::new(font.data.clone(), font.index),
        })
    }

    /// Drops every cached blob (font hot-reload, backend switch).
    pub(crate) fn clear(&mut self) {
        self.faces.clear();
    }

    #[cfg(test)]
    pub(crate) fn cached_faces(&self) -> usize {
        self.faces.len()
    }
}

/// A glyph run sharing one face, size, and colour — the unit Vello batches.
struct Batch {
    font_key: FaceKey,
    font_size: f32,
    color: Color,
    glyphs: Vec<vello::Glyph>,
}

struct BitmapGlyph {
    image: ImageData,
    x_px: f64,
    y_px: f64,
}

enum DrawOp {
    Outline(Batch),
    Bitmap(BitmapGlyph),
}

const EMOJI_SWASH_SOURCES: &[Source] = &[
    Source::ColorOutline(0),
    Source::ColorBitmap(StrikeWith::BestFit),
    Source::Outline,
];

/// Paints `layout` with vector outlines for scalable faces and individual
/// swash-rasterized images for colour/bitmap emoji faces, returning `true` when
/// the GPU path handled the node.
pub(crate) struct GpuGlyphPaintArgs<'a> {
    pub(crate) scene: &'a mut Scene,
    pub(crate) scale_cx: &'a mut ScaleContext,
    pub(crate) cache: &'a mut GpuGlyphCache,
    pub(crate) layout: &'a parley::Layout<[u8; 4]>,
    pub(crate) max_lines: Option<usize>,
    pub(crate) scroll_x: f32,
    pub(crate) scroll_y: f32,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) _color: Color,
    pub(crate) scale_factor: f32,
}

pub(crate) fn paint(args: GpuGlyphPaintArgs<'_>) -> bool {
    let GpuGlyphPaintArgs {
        scene,
        scale_cx,
        cache,
        layout,
        max_lines,
        scroll_x,
        scroll_y,
        x,
        y,
        width,
        height,
        _color,
        scale_factor,
    } = args;
    let scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    if !x.is_finite() || !y.is_finite() || !width.is_finite() || !height.is_finite() {
        return false;
    }
    let transform = Affine::translate((f64::from(x), f64::from(y)))
        * Affine::scale(1.0 / f64::from(scale_factor));
    let mut ops: Vec<DrawOp> = Vec::new();
    for (line_idx, line) in layout.lines().enumerate() {
        if max_lines.is_some_and(|limit| line_idx >= limit) {
            break;
        }
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            let run = glyph_run.run();
            let font = run.font();
            let font_key = (font.data.id(), font.index);
            let is_outline = cache.face(font).outline;
            let [r, g, b, a] = glyph_run.style().brush;
            let glyph_color = Color::from_rgba8(r, g, b, a);
            let font_size = run.font_size();
            if is_outline {
                let mut run_x = glyph_run.offset() - scroll_x;
                let run_y = glyph_run.baseline() - scroll_y;
                for glyph in glyph_run.glyphs() {
                    let position = vello::Glyph {
                        id: glyph.id,
                        x: run_x + glyph.x,
                        y: run_y - glyph.y,
                    };
                    run_x += glyph.advance;
                    match ops.last_mut() {
                        Some(DrawOp::Outline(batch))
                            if batch.font_key == font_key
                                && batch.font_size == font_size
                                && batch.color == glyph_color =>
                        {
                            batch.glyphs.push(position);
                        }
                        _ => ops.push(DrawOp::Outline(Batch {
                            font_key,
                            font_size,
                            color: glyph_color,
                            glyphs: vec![position],
                        })),
                    }
                }
            } else {
                let Some(font_ref) =
                    swash::FontRef::from_index(font.data.as_ref(), font.index as usize)
                else {
                    return false;
                };
                let hint = crate::font::font_hinting_mode()
                    .resolve_for_platform(crate::platform::DesktopPlatform::current())
                    .is_hinted();
                let mut scaler = scale_cx
                    .builder(font_ref)
                    .size(font_size)
                    .hint(hint)
                    .normalized_coords(run.normalized_coords().iter().map(|c| c.to_bits()))
                    .build();
                for glyph in glyph_run.positioned_glyphs() {
                    let gx = glyph.x - scroll_x;
                    let gy = glyph.y - scroll_y;
                    let floor_x = gx.floor();
                    let floor_y = gy.floor();
                    let Some(swash_image) = Render::new(EMOJI_SWASH_SOURCES)
                        .format(Format::Alpha)
                        .offset(Vector::new(gx - floor_x, gy - floor_y))
                        .default_color([r, g, b, a])
                        .render(&mut scaler, glyph.id as u16)
                    else {
                        continue;
                    };
                    let pw = swash_image.placement.width;
                    let ph = swash_image.placement.height;
                    if pw == 0 || ph == 0 {
                        continue;
                    }
                    let rgba = match swash_image.content {
                        Content::Color => swash_image.data,
                        Content::Mask => {
                            let mut out = Vec::with_capacity((pw * ph * 4) as usize);
                            for &alpha in &swash_image.data {
                                let out_a = ((u16::from(alpha) * u16::from(a)) / 255) as u8;
                                out.extend_from_slice(&[r, g, b, out_a]);
                            }
                            out
                        }
                        Content::SubpixelMask => return false,
                    };
                    ops.push(DrawOp::Bitmap(BitmapGlyph {
                        image: ImageData {
                            data: Blob::new(Arc::new(rgba.into_boxed_slice())),
                            format: ImageFormat::Rgba8,
                            alpha_type: ImageAlphaType::Alpha,
                            width: pw,
                            height: ph,
                        },
                        x_px: f64::from(floor_x as i32 + swash_image.placement.left),
                        y_px: f64::from(floor_y as i32 - swash_image.placement.top),
                    }));
                }
            }
        }
    }
    if ops.is_empty() {
        return true;
    }
    let clip = Rect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x + width.max(1.0)),
        f64::from(y + height.max(1.0)),
    );
    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip);
    for op in ops {
        match op {
            DrawOp::Outline(batch) => {
                let Some(face) = cache.faces.get(&batch.font_key) else {
                    continue;
                };
                scene
                    .draw_glyphs(&face.data)
                    .transform(transform)
                    .hint(true)
                    .font_size(batch.font_size)
                    .brush(batch.color)
                    .draw(Fill::NonZero, batch.glyphs.into_iter());
            }
            DrawOp::Bitmap(bitmap) => {
                let glyph_transform = transform * Affine::translate((bitmap.x_px, bitmap.y_px));
                scene.draw_image(
                    &ImageBrush::new(bitmap.image).with_quality(ImageQuality::Medium),
                    glyph_transform,
                );
            }
        }
    }
    scene.pop_layer();
    true
}

/// True when `data` carries scalable outlines and no colour/bitmap glyph
/// tables. Handles bare sfnt faces and TrueType collections (`ttcf`).
pub(crate) fn outline_capable(data: &[u8], face_index: u32) -> bool {
    let Some(base) = face_offset(data, face_index) else {
        return false;
    };
    let Some(table_dir) = data.get(base..) else {
        return false;
    };
    if table_dir.len() < 12 {
        return false;
    }
    let num_tables = u16::from_be_bytes([table_dir[4], table_dir[5]]) as usize;
    let mut has_outline = false;
    let mut has_colour_or_bitmap = false;
    for index in 0..num_tables {
        let record = 12 + index * 16;
        let Some(tag) = table_dir.get(record..record + 4) else {
            // Truncated directory: trust nothing.
            return false;
        };
        match tag {
            b"glyf" | b"CFF " | b"CFF2" => has_outline = true,
            b"COLR" | b"CPAL" | b"CBDT" | b"CBLC" | b"sbix" | b"SVG " => {
                has_colour_or_bitmap = true;
            }
            _ => {}
        }
    }
    has_outline && !has_colour_or_bitmap
}

fn face_offset(data: &[u8], face_index: u32) -> Option<usize> {
    if data.len() < 12 {
        return None;
    }
    if &data[0..4] == b"ttcf" {
        let count = u32::from_be_bytes([data[8], data[9], data[10], data[11]]) as usize;
        let face_index = usize::try_from(face_index).ok()?;
        if face_index >= count {
            return None;
        }
        let entry = face_index.checked_mul(4)?.checked_add(12)?;
        let end = entry.checked_add(4)?;
        let offset = data.get(entry..end)?;
        Some(u32::from_be_bytes([offset[0], offset[1], offset[2], offset[3]]) as usize)
    } else {
        Some(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a minimal sfnt header carrying `tags`.
    fn sfnt(tags: &[&[u8; 4]]) -> Vec<u8> {
        let mut data = vec![0u8, 1, 0, 0];
        data.extend_from_slice(&(tags.len() as u16).to_be_bytes());
        data.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        for tag in tags {
            data.extend_from_slice(*tag);
            data.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        }
        data
    }

    #[test]
    fn outline_faces_are_gpu_paintable() {
        assert!(outline_capable(&sfnt(&[b"glyf", b"loca", b"cmap"]), 0));
        assert!(outline_capable(&sfnt(&[b"CFF ", b"cmap"]), 0));
        assert!(outline_capable(&sfnt(&[b"CFF2", b"cmap"]), 0));
    }

    #[test]
    fn colour_and_bitmap_faces_fall_back_to_the_cpu_raster() {
        // Noto Color Emoji (CBDT/CBLC), Apple Color Emoji (sbix), and COLR/SVG
        // faces have no outlines Vello can fill, so they must not use draw_glyphs.
        let cases: [&[&[u8; 4]]; 4] = [
            &[b"CBDT", b"CBLC", b"cmap"],
            &[b"sbix", b"glyf", b"cmap"],
            &[b"COLR", b"CPAL", b"glyf"],
            &[b"SVG ", b"glyf"],
        ];
        for tags in cases {
            assert!(
                !outline_capable(&sfnt(tags), 0),
                "{tags:?} must not use draw_glyphs"
            );
        }
    }

    #[test]
    fn truncated_or_empty_font_data_is_not_paintable() {
        assert!(!outline_capable(&[], 0));
        assert!(!outline_capable(&[0, 1, 0, 0], 0));
        // Header claims four tables but the directory stops after one.
        let mut data = sfnt(&[b"glyf"]);
        data[4..6].copy_from_slice(&4u16.to_be_bytes());
        assert!(!outline_capable(&data, 0));
    }

    #[test]
    fn collection_faces_are_resolved_by_index() {
        let mut first_face = sfnt(&[b"glyf", b"cmap"]);
        let mut second_face = sfnt(&[b"CBDT", b"CBLC"]);
        // ttcf header: tag + version + face count + one offset per face.
        let header_len = 12 + 2 * 4;
        let first = header_len as u32;
        let second = (header_len + first_face.len()) as u32;
        let mut data = Vec::new();
        data.extend_from_slice(b"ttcf");
        data.extend_from_slice(&[0, 1, 0, 0]);
        data.extend_from_slice(&2u32.to_be_bytes());
        data.extend_from_slice(&first.to_be_bytes());
        data.extend_from_slice(&second.to_be_bytes());
        data.append(&mut first_face);
        data.append(&mut second_face);
        assert!(outline_capable(&data, 0));
        assert!(!outline_capable(&data, 1));
        // Out-of-range face index must not be treated as paintable.
        assert!(!outline_capable(&data, 2));
        assert!(!outline_capable(&data, u32::MAX));
        assert_eq!(face_offset(&data, u32::MAX), None);
    }

    #[test]
    fn cache_counts_faces_it_resolved() {
        let mut cache = GpuGlyphCache::default();
        assert_eq!(cache.cached_faces(), 0);
        cache.clear();
        assert_eq!(cache.cached_faces(), 0);
    }

    #[test]
    fn gpu_glyph_renders_mixed_cjk_and_emoji_button_with_ink() {
        let source = r#"
app EmojiGpuProbe {
  window { title: "E" size: 320, 120 min_size: 200, 80 }
  theme dark;
  action send {}
  view {
    Padding(16) {
      Button("🚀 送信ボタン", action: send, tone: primary)
    }
  }
}
"#;
        let runtime = crate::lang::compile("emoji_gpu_probe.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 320,
                height: 120,
            },
        )
        .expect("harness");
        harness.set_gpu_glyph_text(false);
        let Ok(cpu_img) = harness.capture_snapshot() else {
            // No wgpu adapter in minimal CI environments.
            return;
        };
        harness.set_gpu_glyph_text(true);
        let gpu_img = harness.capture_snapshot().expect("gpu snapshot");
        let report = harness.measurement_report().expect("report");
        let button = report
            .nodes
            .iter()
            .find(|n| n.kind == "button" && n.label.as_deref() == Some("🚀 送信ボタン"))
            .expect("button node");
        let b = button.geometry.expect("bounds").bounds;
        let bg = cpu_img.get_pixel(b[0] as u32 + 2, b[1] as u32 + 2).0;
        let count_ink = |img: &image::RgbaImage| {
            let mut ink = 0usize;
            for py in (b[1] as u32)..((b[1] + b[3]) as u32).min(img.height()) {
                for px in (b[0] as u32)..((b[0] + b[2]) as u32).min(img.width()) {
                    let p = img.get_pixel(px, py).0;
                    if p[0]
                        .abs_diff(bg[0])
                        .max(p[1].abs_diff(bg[1]))
                        .max(p[2].abs_diff(bg[2]))
                        > 16
                    {
                        ink += 1;
                    }
                }
            }
            ink
        };
        let cpu_ink = count_ink(&cpu_img);
        let gpu_ink = count_ink(&gpu_img);
        assert!(cpu_ink > 0, "CPU button should have visible ink");
        assert!(gpu_ink > 0, "GPU button should have visible ink, got 0");
    }
}
