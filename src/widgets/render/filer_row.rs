//! REQ-FILER-ROW — a gorgeous, self-contained Vello paint adapter for file rows.
//!
//! It is deliberately a *pure paint adapter*: it owns the selected
//! squircle pill, focus ring, accent glyph tile / thumbnail slot, the four text
//! columns and the bottom hairline, but it never touches layout or hit testing.
//!
//! Design notes
//! ------------
//! * The selection pill uses [`smooth_rounded_rect_path`] with a smoothing
//!   factor of 1.0, i.e. cubic corner handles at the G2-continuous limit, so it
//!   reads as a continuous-corner squircle rather than a circular rounded rect.
//! * Focus is a *thin, low-alpha ring* around the pill, never a filled flood:
//!   the selected fill and the focus affordance remain independent signals.
//! * Labels are rasterized with Cosmic Text into an `ImageBrush`. A bundled
//!   fallback font is loaded into the thread-local `FontSystem` so glyph ink is
//!   guaranteed on every host, and the monospaced face gives the size/modified
//!   columns tabular-ish spacing without a separate shaping pass.
//! * Every input is finite-sanitized and every string is char-capped. A hostile
//!   rectangle (NaN / inf / degenerate / enormous) is a true no-op.
//!
//! Residual
//! --------
//! The actual thumbnail *image* is drawn by the engine's `AssetImage` pass;
//! this adapter only reserves and decorates the tile when
//! [`FilerRow::has_thumbnail`] is set. Text is re-rasterized per paint call
//! (thread-local font system, no image cache); an engine-owned cache can be
//! layered on later without changing the public API.

use std::{cell::RefCell, sync::Arc};

use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap,
};
use vello::{
    Scene,
    kurbo::{Affine, Rect, Stroke},
    peniko::{Blob, Color, Fill, ImageAlphaType, ImageBrush, ImageData, ImageFormat},
};

use crate::{
    theme::{Theme, UiDensity},
    widgets::render::squircle::smooth_rounded_rect_path,
};

/// Maximum number of Unicode scalar values rasterized for one label. Long
/// file names are char-truncated (on a boundary) with an ellipsis.
const MAX_LABEL_CHARS: usize = 96;
const MAX_CHIP_CHARS: usize = 24;
const MIN_FONT_SIZE: f32 = 6.0;
const MAX_FONT_SIZE: f32 = 48.0;
/// Rectangles wider/taller than this are treated as hostile and ignored.
const MAX_ROW_EXTENT: f64 = 16_384.0;
/// Deterministic monospaced face for ink in the pin and tabular metadata.
const LABEL_FONT: &str = "Fira Mono";
const FALLBACK_FONT: &[u8] = include_bytes!("../../../tests/fixtures/fonts/FiraMono-Medium.ttf");

// ---------------------------------------------------------------------------
// Public data model
// ---------------------------------------------------------------------------

/// One file-manager row. All fields are public and the builder methods consume
/// and return `self`, so rows read naturally:
///
/// `FilerRow::new("Notes.md").subtitle("Markdown document").kind_glyph('≡')`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilerRow {
    pub name: String,
    pub subtitle: String,
    pub kind_glyph: char,
    pub size_label: String,
    pub modified_label: String,
    pub selected: bool,
    pub focused: bool,
    pub has_thumbnail: bool,
    pub shortcut_hint: Option<String>,
}

impl FilerRow {
    /// A row with a name and quiet, sensible defaults for every other field.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            subtitle: String::new(),
            kind_glyph: '·',
            size_label: String::new(),
            modified_label: String::new(),
            selected: false,
            focused: false,
            has_thumbnail: false,
            shortcut_hint: None,
        }
    }

    pub fn subtitle(mut self, value: impl Into<String>) -> Self {
        self.subtitle = value.into();
        self
    }

    pub fn kind_glyph(mut self, glyph: char) -> Self {
        self.kind_glyph = glyph;
        self
    }

    pub fn size_label(mut self, value: impl Into<String>) -> Self {
        self.size_label = value.into();
        self
    }

    pub fn modified_label(mut self, value: impl Into<String>) -> Self {
        self.modified_label = value.into();
        self
    }

    pub fn selected(mut self, value: bool) -> Self {
        self.selected = value;
        self
    }

    pub fn focused(mut self, value: bool) -> Self {
        self.focused = value;
        self
    }

    pub fn has_thumbnail(mut self, value: bool) -> Self {
        self.has_thumbnail = value;
        self
    }

    pub fn shortcut_hint(mut self, value: impl Into<String>) -> Self {
        self.shortcut_hint = Some(value.into());
        self
    }

    pub fn clear_shortcut(mut self) -> Self {
        self.shortcut_hint = None;
        self
    }
}

/// Layout metrics for one row. Every field is public so callers can fine-tune
/// a preset; [`FilerRowMetrics::sanitized`] is applied by the paint entry point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilerRowMetrics {
    pub row_height: f32,
    pub icon_size: f32,
    pub radius: f32,
    pub padding_x: f32,
    pub gap: f32,
    pub name_font_size: f32,
    pub subtitle_font_size: f32,
    pub meta_font_size: f32,
    pub meta_column_width: f32,
    pub focus_ring_width: f32,
    pub divider_alpha: f32,
    pub corner_smoothing: f32,
}

impl FilerRowMetrics {
    /// Dense list: 34px rows with a 22px icon tile.
    pub fn compact() -> Self {
        Self {
            row_height: 34.0,
            icon_size: 22.0,
            radius: 8.0,
            padding_x: 10.0,
            gap: 8.0,
            name_font_size: 14.0,
            subtitle_font_size: 10.0,
            meta_font_size: 10.0,
            meta_column_width: 66.0,
            focus_ring_width: 1.25,
            divider_alpha: 40.0,
            corner_smoothing: 1.0,
        }
    }

    /// Default desktop list: 44px rows, 28px icon, 15px primary name.
    pub fn standard() -> Self {
        Self {
            row_height: 44.0,
            icon_size: 28.0,
            radius: 11.0,
            padding_x: 12.0,
            gap: 10.0,
            name_font_size: 15.0,
            subtitle_font_size: 11.0,
            meta_font_size: 11.0,
            meta_column_width: 76.0,
            focus_ring_width: 1.5,
            divider_alpha: 46.0,
            corner_smoothing: 1.0,
        }
    }

    /// Spacious list: 56px rows with a 38px icon tile.
    pub fn comfortable() -> Self {
        Self {
            row_height: 56.0,
            icon_size: 38.0,
            radius: 14.0,
            padding_x: 16.0,
            gap: 14.0,
            name_font_size: 16.0,
            subtitle_font_size: 12.0,
            meta_font_size: 12.0,
            meta_column_width: 88.0,
            focus_ring_width: 2.0,
            divider_alpha: 50.0,
            corner_smoothing: 1.0,
        }
    }

    /// Select a preset from the theme's density token. Typography is kept
    /// readable in every preset; density only moves row/tile dimensions.
    pub fn for_theme(theme: &Theme) -> Self {
        match theme.density {
            UiDensity::Compact => Self::compact(),
            UiDensity::Comfortable => Self::comfortable(),
            UiDensity::Standard => Self::standard(),
        }
    }

    /// Clamp every field to a finite, paint-safe range. NaN / infinities fall
    /// back to the `standard()` value for that field.
    pub fn sanitized(&self) -> Self {
        let f = |value: f32, lo: f32, hi: f32, fallback: f32| {
            if value.is_finite() {
                value.clamp(lo, hi)
            } else {
                fallback
            }
        };
        let base = Self::standard();
        Self {
            row_height: f(self.row_height, 12.0, 160.0, base.row_height),
            icon_size: f(self.icon_size, 8.0, 128.0, base.icon_size),
            radius: f(self.radius, 0.0, 48.0, base.radius),
            padding_x: f(self.padding_x, 0.0, 64.0, base.padding_x),
            gap: f(self.gap, 0.0, 48.0, base.gap),
            name_font_size: f(
                self.name_font_size,
                MIN_FONT_SIZE,
                32.0,
                base.name_font_size,
            ),
            subtitle_font_size: f(
                self.subtitle_font_size,
                MIN_FONT_SIZE,
                24.0,
                base.subtitle_font_size,
            ),
            meta_font_size: f(
                self.meta_font_size,
                MIN_FONT_SIZE,
                20.0,
                base.meta_font_size,
            ),
            meta_column_width: f(self.meta_column_width, 24.0, 240.0, base.meta_column_width),
            focus_ring_width: f(self.focus_ring_width, 0.0, 6.0, base.focus_ring_width),
            divider_alpha: f(self.divider_alpha, 0.0, 255.0, base.divider_alpha),
            corner_smoothing: f(self.corner_smoothing, 0.0, 1.0, base.corner_smoothing),
        }
    }
}

impl Default for FilerRowMetrics {
    fn default() -> Self {
        Self::standard()
    }
}

// ---------------------------------------------------------------------------
// Finite-safety helpers
// ---------------------------------------------------------------------------

/// Normalize the row rect, or `None` when it cannot safely be painted.
fn sanitize_rect(rect: Rect) -> Option<Rect> {
    let (mut x0, mut y0, mut x1, mut y1) = (rect.x0, rect.y0, rect.x1, rect.y1);
    if ![x0, y0, x1, y1].iter().all(|value| value.is_finite()) {
        return None;
    }
    if x0 > x1 {
        std::mem::swap(&mut x0, &mut x1);
    }
    if y0 > y1 {
        std::mem::swap(&mut y0, &mut y1);
    }
    let (width, height) = (x1 - x0, y1 - y0);
    if width < 8.0 || height < 12.0 || width > MAX_ROW_EXTENT || height > MAX_ROW_EXTENT {
        return None;
    }
    Some(Rect::new(x0, y0, x1, y1))
}

/// Truncate on a `char` boundary and append an ellipsis when shortened.
fn cap_text(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.pop();
        out.push('…');
    }
    out
}

/// Override only the alpha of a peniko color, keeping its RGB identity.
fn with_alpha(color: Color, alpha: u8) -> Color {
    let rgba = color.to_rgba8();
    Color::from_rgba8(rgba.r, rgba.g, rgba.b, alpha)
}

// ---------------------------------------------------------------------------
// Text rasterization (thread-local Cosmic Text + bundled fallback font)
// ---------------------------------------------------------------------------

struct TextRasterizer {
    font_system: FontSystem,
    swash_cache: SwashCache,
}

impl TextRasterizer {
    fn new() -> Self {
        let mut font_system = FontSystem::new();
        // Guarantees glyph coverage even on hosts with no usable font database.
        font_system.db_mut().load_font_data(FALLBACK_FONT.to_vec());
        Self {
            font_system,
            swash_cache: SwashCache::new(),
        }
    }
}

thread_local! {
    static TEXT_RASTERIZER: RefCell<TextRasterizer> = RefCell::new(TextRasterizer::new());
}

/// A rasterized single-line label, already wrapped as a Vello image.
struct LabelRaster {
    width: f32,
    height: f32,
    image: ImageData,
}

/// Rasterize `text` into a small RGBA image. Returns `None` for empty strings
/// or when no glyph produced any coverage (both are safe no-ops).
fn rasterize_label(
    text: &str,
    font_size: f32,
    color: Color,
    max_width: f32,
) -> Option<LabelRaster> {
    let text = cap_text(text, MAX_LABEL_CHARS);
    if text.is_empty() {
        return None;
    }
    let size = if font_size.is_finite() {
        font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
    } else {
        15.0
    };
    let max_width = if max_width.is_finite() {
        max_width.max(8.0).min(2048.0)
    } else {
        256.0
    };
    // The face is monospaced, so 0.64em/char is a safe upper bound on advance.
    let estimate = text.chars().count() as f32 * size * 0.64 + 6.0;
    let width = estimate.max(8.0).min(max_width).ceil() as u32;
    let line_height = size * 1.45;
    let height = (line_height + 4.0).ceil().max(8.0) as u32;
    let rgba = color.to_rgba8();

    TEXT_RASTERIZER.with(|cell| {
        let mut rasterizer = cell.borrow_mut();
        let TextRasterizer {
            font_system,
            swash_cache,
        } = &mut *rasterizer;
        let mut buffer = Buffer::new(font_system, Metrics::new(size, line_height));
        buffer.set_size(Some(width as f32), Some(height as f32));
        buffer.set_wrap(Wrap::None);
        let face = Attrs::new().family(Family::Name(LABEL_FONT));
        buffer.set_rich_text(
            [(text.as_str(), face)],
            &Attrs::new(),
            Shaping::Advanced,
            None,
        );

        let mut pixels = vec![0u8; (width as usize) * (height as usize) * 4];
        buffer.draw(
            font_system,
            swash_cache,
            TextColor::rgba(rgba.r, rgba.g, rgba.b, rgba.a),
            |pixel_x, pixel_y, glyph_width, glyph_height, pixel_color| {
                let [r, g, b, a] = pixel_color.as_rgba();
                for dy in 0..glyph_height {
                    for dx in 0..glyph_width {
                        let target_x = pixel_x + dx as i32;
                        let target_y = pixel_y + dy as i32;
                        if target_x < 0
                            || target_y < 0
                            || target_x >= width as i32
                            || target_y >= height as i32
                        {
                            continue;
                        }
                        let offset = ((target_y as u32 * width + target_x as u32) * 4) as usize;
                        if a >= pixels[offset + 3] {
                            pixels[offset..offset + 4].copy_from_slice(&[r, g, b, a]);
                        }
                    }
                }
            },
        );
        if pixels.chunks_exact(4).all(|pixel| pixel[3] == 0) {
            return None;
        }
        Some(LabelRaster {
            width: width as f32,
            height: height as f32,
            image: ImageData {
                data: Blob::new(Arc::new(pixels.into_boxed_slice())),
                format: ImageFormat::Rgba8,
                alpha_type: ImageAlphaType::Alpha,
                width,
                height,
            },
        })
    })
}

/// Place a raster with its top-left corner at `(x, y)`.
fn draw_label(scene: &mut Scene, raster: LabelRaster, x: f64, y: f64) {
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    scene.draw_image(&ImageBrush::new(raster.image), Affine::translate((x, y)));
}

/// Place a raster with its right edge at `right` (metadata columns).
fn draw_label_right(scene: &mut Scene, raster: LabelRaster, right: f64, y: f64) {
    let x = right - f64::from(raster.width);
    draw_label(scene, raster, x, y);
}

// ---------------------------------------------------------------------------
// Paint entry point
// ---------------------------------------------------------------------------

/// Paint one file row into `scene` within `rect`.
///
/// Invalid rectangles and metrics never panic; hostile rectangles are a no-op.
/// Thumbnail pixels are intentionally *not* drawn here — the engine's
/// `AssetImage` pass draws them over the reserved tile.
pub fn paint_filer_row(
    scene: &mut Scene,
    rect: Rect,
    row: &FilerRow,
    theme: &Theme,
    metrics: &FilerRowMetrics,
) {
    let Some(rect) = sanitize_rect(rect) else {
        return;
    };
    let m = metrics.sanitized();
    let (x0, y0, x1, y1) = (rect.x0, rect.y0, rect.x1, rect.y1);
    let height = y1 - y0;

    // --- selected pill: G2-continuous squircle + crisp accent border --------
    let pill_inset_y = ((height - f64::from(m.row_height).min(height - 2.0)) * 0.5).max(1.0);
    let pill = Rect::new(x0 + 1.0, y0 + pill_inset_y, x1 - 1.0, y1 - pill_inset_y);
    if pill.x1 <= pill.x0 || pill.y1 <= pill.y0 {
        return;
    }
    let pill_path = smooth_rounded_rect_path(
        pill.x0,
        pill.y0,
        pill.x1,
        pill.y1,
        f64::from(m.radius),
        m.corner_smoothing,
    );
    if row.selected {
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            theme.selection,
            None,
            &pill_path,
        );
        scene.stroke(
            &Stroke::new(1.0),
            Affine::IDENTITY,
            with_alpha(theme.accent, 220),
            None,
            &pill_path,
        );
    }
    if row.focused {
        // A thin, low-alpha outline — deliberately not a filled flood.
        let outer = Rect::new(pill.x0 - 1.5, pill.y0 - 1.5, pill.x1 + 1.5, pill.y1 + 1.5);
        let ring_path = smooth_rounded_rect_path(
            outer.x0,
            outer.y0,
            outer.x1,
            outer.y1,
            f64::from(m.radius + 2.0),
            m.corner_smoothing,
        );
        scene.stroke(
            &Stroke::new(f64::from(m.focus_ring_width)),
            Affine::IDENTITY,
            with_alpha(theme.focus_ring, 130),
            None,
            &ring_path,
        );
    }

    // --- icon tile / thumbnail slot -----------------------------------------
    let tile_size = f64::from(m.icon_size).min(height - 4.0).max(4.0);
    let tile_x = x0 + f64::from(m.padding_x);
    let tile_y = (y0 + y1 - tile_size) * 0.5;
    let tile = Rect::new(tile_x, tile_y, tile_x + tile_size, tile_y + tile_size);
    let tile_path = smooth_rounded_rect_path(
        tile.x0,
        tile.y0,
        tile.x1,
        tile.y1,
        (tile_size * 0.28).min(f64::from(m.radius)),
        m.corner_smoothing,
    );
    if row.has_thumbnail {
        // Reserve the slot: a quiet inset well. The engine paints the image.
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            with_alpha(theme.surface, 72),
            None,
            &tile_path,
        );
        scene.stroke(
            &Stroke::new(1.0),
            Affine::IDENTITY,
            with_alpha(theme.secondary_text, 78),
            None,
            &tile_path,
        );
    } else {
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            with_alpha(theme.accent, 48),
            None,
            &tile_path,
        );
        scene.stroke(
            &Stroke::new(1.0),
            Affine::IDENTITY,
            with_alpha(theme.accent, 140),
            None,
            &tile_path,
        );
        if let Some(glyph) = rasterize_label(
            &row.kind_glyph.to_string(),
            m.icon_size * 0.62,
            theme.accent_text,
            m.icon_size - 4.0,
        ) {
            let glyph_x = tile_x + (tile_size - f64::from(glyph.width)) * 0.5;
            let glyph_y = tile_y + (tile_size - f64::from(glyph.height)) * 0.5;
            draw_label(scene, glyph, glyph_x, glyph_y);
        }
    }

    // --- right column budget: metadata + optional shortcut chip -------------
    let chip_label = row
        .shortcut_hint
        .as_deref()
        .map(|hint| cap_text(hint, MAX_CHIP_CHARS))
        .filter(|hint| !hint.is_empty());
    let chip_width = match &chip_label {
        Some(hint) => (hint.chars().count() as f32 * m.meta_font_size * 0.62 + 18.0)
            .min(132.0)
            .max(24.0),
        None => 0.0,
    };
    let meta_right = x1
        - f64::from(m.padding_x)
        - f64::from(chip_width)
        - if chip_width > 0.0 {
            f64::from(m.gap)
        } else {
            0.0
        };
    let column = f64::from(m.meta_column_width);
    let size_right = meta_right - column - f64::from(m.gap) * 0.6;
    let text_right = size_right - column - f64::from(m.gap) * 0.6;

    // --- primary name + muted subtitle --------------------------------------
    let text_x = tile.x1 + f64::from(m.gap);
    let name_width = (text_right - text_x).max(16.0) as f32;
    let stack_height = f64::from(m.name_font_size + m.subtitle_font_size + 4.0);
    let name_y = y0 + ((height - stack_height) * 0.5).max(1.0);
    if let Some(name) = rasterize_label(&row.name, m.name_font_size, theme.text, name_width) {
        draw_label(scene, name, text_x, name_y);
    }
    if let Some(subtitle) = rasterize_label(
        &row.subtitle,
        m.subtitle_font_size,
        theme.secondary_text,
        name_width,
    ) {
        draw_label(
            scene,
            subtitle,
            text_x,
            name_y + f64::from(m.name_font_size) * 1.2,
        );
    }

    // --- right-aligned, tabular-ish size + modified labels ------------------
    let meta_y = y0 + (height - f64::from(m.meta_font_size) * 1.5) * 0.5;
    let meta_width = m.meta_column_width - 4.0;
    if let Some(size) = rasterize_label(
        &row.size_label,
        m.meta_font_size,
        with_alpha(theme.text, 196),
        meta_width,
    ) {
        draw_label_right(scene, size, size_right, meta_y);
    }
    if let Some(modified) = rasterize_label(
        &row.modified_label,
        m.meta_font_size,
        with_alpha(theme.secondary_text, 214),
        meta_width,
    ) {
        draw_label_right(scene, modified, meta_right, meta_y);
    }

    // --- optional shortcut chip ---------------------------------------------
    if let Some(hint) = chip_label {
        let chip_y = y0 + (height - 18.0) * 0.5;
        let chip = Rect::new(
            meta_right + f64::from(m.gap),
            chip_y,
            x1 - f64::from(m.padding_x),
            chip_y + 18.0,
        );
        if chip.x1 > chip.x0 && chip.y1 > chip.y0 {
            let chip_path = smooth_rounded_rect_path(
                chip.x0,
                chip.y0,
                chip.x1,
                chip.y1,
                6.0,
                m.corner_smoothing,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                with_alpha(theme.surface, 96),
                None,
                &chip_path,
            );
            scene.stroke(
                &Stroke::new(1.0),
                Affine::IDENTITY,
                with_alpha(theme.secondary_text, 86),
                None,
                &chip_path,
            );
            if let Some(label) = rasterize_label(
                &hint,
                m.meta_font_size,
                theme.secondary_text,
                m.meta_column_width.max(chip_width) - 10.0,
            ) {
                let label_x = chip.x0 + (chip.width() - f64::from(label.width)) * 0.5;
                let label_y = chip.y0 + (chip.height() - f64::from(label.height)) * 0.5;
                draw_label(scene, label, label_x, label_y);
            }
        }
    }

    // --- bottom hairline divider --------------------------------------------
    let divider = Rect::new(
        x0 + f64::from(m.padding_x),
        y1 - 1.0,
        x1 - f64::from(m.padding_x),
        y1,
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        with_alpha(theme.surface_border, m.divider_alpha as u8),
        None,
        &divider,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_text_on_char_boundaries() {
        assert_eq!(cap_text("", 4), "");
        assert_eq!(cap_text("abcd", 4), "abcd");
        assert_eq!(cap_text("abcdef", 4), "abc…");
        assert_eq!(cap_text("あいうえお", 2), "あ…");
    }

    #[test]
    fn sanitized_metrics_are_finite_and_ranged() {
        let hostile = FilerRowMetrics {
            row_height: f32::NAN,
            icon_size: f32::INFINITY,
            radius: -50.0,
            padding_x: f32::NAN,
            gap: -1.0,
            name_font_size: 0.0,
            subtitle_font_size: f32::NAN,
            meta_font_size: 1000.0,
            meta_column_width: f32::NEG_INFINITY,
            focus_ring_width: -3.0,
            divider_alpha: 900.0,
            corner_smoothing: f32::NAN,
        };
        let safe = hostile.sanitized();
        for value in [
            safe.row_height,
            safe.icon_size,
            safe.radius,
            safe.padding_x,
            safe.gap,
            safe.name_font_size,
            safe.subtitle_font_size,
            safe.meta_font_size,
            safe.meta_column_width,
            safe.focus_ring_width,
            safe.divider_alpha,
            safe.corner_smoothing,
        ] {
            assert!(value.is_finite(), "non-finite sanitized metric: {value}");
        }
        assert_eq!(safe.corner_smoothing, 1.0);
        assert_eq!(safe.radius, 0.0);
        assert_eq!(safe.divider_alpha, 255.0);
    }

    #[test]
    fn presets_differ_in_row_height() {
        let compact = FilerRowMetrics::compact().row_height;
        let standard = FilerRowMetrics::standard().row_height;
        let comfortable = FilerRowMetrics::comfortable().row_height;
        assert!(compact < standard && standard < comfortable);
    }

    #[test]
    fn hostile_rects_are_rejected() {
        assert!(sanitize_rect(Rect::new(f64::NAN, 0.0, 10.0, 10.0)).is_none());
        assert!(sanitize_rect(Rect::new(0.0, 0.0, f64::INFINITY, 10.0)).is_none());
        assert!(sanitize_rect(Rect::new(0.0, 0.0, 0.0, 0.0)).is_none());
        assert!(sanitize_rect(Rect::new(0.0, 0.0, 4.0, 4.0)).is_none());
        assert!(sanitize_rect(Rect::new(10.0, 0.0, 0.0, 40.0)).is_some());
    }
}
