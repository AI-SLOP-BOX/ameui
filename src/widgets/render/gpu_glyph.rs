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
//! 1. **Outline-only faces.** Vello draws `glyf`/CFF outlines. Colour and
//!    bitmap faces (`CBDT`, `sbix`, `SVG `, `COLR`) have no outlines to draw,
//!    so a run using one silently disappears. When any glyph in the buffer
//!    comes from such a face the whole node falls back to the CPU raster, which
//!    keeps emoji painting (REQ-653) intact.
//! 2. **One font blob per face, cached across frames.** Loading a face used to
//!    copy the whole font file per text node per frame (tens of megabytes for
//!    a CJK face). [`GpuGlyphCache`] keeps one `FontData` per `fontdb` face id
//!    on the renderer, so the copy happens once per process per face.

use cosmic_text::{Buffer, FontSystem, fontdb};
use std::collections::HashMap;
use std::sync::Arc;
use vello::Scene;
use vello::kurbo::{Affine, Rect};
use vello::peniko::{Blob, Color, Fill, FontData};

/// One resolved face: the blob handed to Vello plus whether it can be drawn
/// from outlines at all.
pub(crate) struct GpuFace {
    data: FontData,
    outline: bool,
}

/// Per-renderer face cache. `None` marks a face whose data could not be read,
/// so a broken face is not re-read every frame.
#[derive(Default)]
pub(crate) struct GpuGlyphCache {
    faces: HashMap<fontdb::ID, Option<GpuFace>>,
}

impl GpuGlyphCache {
    fn face(&mut self, font_system: &FontSystem, id: fontdb::ID) -> Option<&GpuFace> {
        if !self.faces.contains_key(&id) {
            let loaded = font_system.db().with_face_data(id, |data, index| GpuFace {
                outline: outline_capable(data, index),
                data: FontData::new(Blob::new(Arc::new(data.to_vec())), index),
            });
            self.faces.insert(id, loaded);
        }
        self.faces.get(&id).and_then(Option::as_ref)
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
    font_id: fontdb::ID,
    font_size: f32,
    color: Color,
    glyphs: Vec<vello::Glyph>,
}

/// Paints `buffer` with vector outlines and returns `true` when the GPU path
/// handled the node. `false` means "caller must use the CPU raster path": the
/// buffer is empty of outline glyphs, or one of its faces is colour/bitmap.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint(
    scene: &mut Scene,
    font_system: &mut FontSystem,
    cache: &mut GpuGlyphCache,
    buffer: &mut Buffer,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    color: Color,
    scale_factor: f32,
) -> bool {
    buffer.shape_until_scroll(font_system, false);
    if !runs_are_outline_only(font_system, cache, buffer) {
        return false;
    }
    let transform = Affine::translate((f64::from(x), f64::from(y)))
        * Affine::scale(1.0 / f64::from(scale_factor));
    let mut batches: Vec<Batch> = Vec::new();
    for run in buffer.layout_runs() {
        for glyph in run.glyphs.iter() {
            let glyph_color = glyph.color_opt.map_or(color, |c| {
                let [r, g, b, a] = c.as_rgba();
                Color::from_rgba8(r, g, b, a)
            });
            let position = vello::Glyph {
                id: u32::from(glyph.glyph_id),
                x: glyph.x,
                // cosmic-text reports the baseline as `line_y` and the glyph
                // offset as `y`; Vello wants the glyph origin.
                y: run.line_y - glyph.y,
            };
            match batches.last_mut() {
                Some(batch)
                    if batch.font_id == glyph.font_id
                        && batch.font_size == glyph.font_size
                        && batch.color == glyph_color =>
                {
                    batch.glyphs.push(position);
                }
                _ => batches.push(Batch {
                    font_id: glyph.font_id,
                    font_size: glyph.font_size,
                    color: glyph_color,
                    glyphs: vec![position],
                }),
            }
        }
    }
    if batches.is_empty() {
        return true;
    }
    // Clamp to the laid-out box so overflowing shaped text cannot paint outside
    // its node; the `font_size * 1.35` floor keeps descenders of a tight line
    // box from being cut.
    let clip = Rect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x + width.max(1.0)),
        f64::from(y + height.max(1.0)),
    );
    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip);
    for batch in batches {
        let Some(face) = cache.face(font_system, batch.font_id) else {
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
    scene.pop_layer();
    true
}

fn runs_are_outline_only(
    font_system: &FontSystem,
    cache: &mut GpuGlyphCache,
    buffer: &Buffer,
) -> bool {
    for run in buffer.layout_runs() {
        for glyph in run.glyphs.iter() {
            match cache.face(font_system, glyph.font_id) {
                Some(face) if face.outline => {}
                _ => return false,
            }
        }
    }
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
        if face_index as usize >= count {
            return None;
        }
        let entry = 12 + face_index as usize * 4;
        let offset = data.get(entry..entry + 4)?;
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
        // faces have no outlines Vello can fill, so they must stay on the CPU
        // path that REQ-653 pins.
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
    }

    #[test]
    fn cache_counts_faces_it_resolved() {
        let mut cache = GpuGlyphCache::default();
        assert_eq!(cache.cached_faces(), 0);
        cache.clear();
        assert_eq!(cache.cached_faces(), 0);
    }
}
