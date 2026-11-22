//! Raycast-style launcher result-row paint adapter.
//!
//! This is a self-contained Vello raster adapter: it takes a plain descriptor
//! ([`LauncherRow`]), a scene rect and a [`Theme`], and paints a polished result
//! row — a squircle selection pill, an accent icon tile, two text tiers, a
//! category chip and a right-aligned shortcut hint. It deliberately does *not*
//! depend on `WidgetRenderer` state so a headless pin can rasterize the exact
//! same function the renderer would call.
//!
//! Two existing helpers are reused rather than reinvented:
//!   * `super::render::squircle::smooth_rounded_rect_path` for every rounded
//!     surface (the pill, icon tile and chips).
//!   * the cosmic-text raster pattern from `app::canvas_text` / `render::text`
//!     for glyphs. That helper is private to `app`, so a small local,
//!     thread-local text engine mirrors it instead of duplicating font-system
//!     setup per call.
//!
//! Everything is finite-safe: non-finite rects are sanitized (or rejected),
//! all derived sizes are clamped positive, and the squircle path itself is a
//! total helper. Wiring the row into a real `ViewKind` / `lang::compile` is
//! intentionally out of scope (residual); this module owns only the paint side
//! plus its pure geometry model.

use std::{cell::RefCell, sync::Arc};

use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, SwashCache,
};
use vello::{
    Scene,
    kurbo::{Affine, Rect, Stroke},
    peniko::{Blob, Color, Fill, ImageAlphaType, ImageBrush, ImageData, ImageFormat},
};

use crate::theme::{Theme, UiDensity};

use super::DEFAULT_UI_FONT_FAMILY;
use super::render::squircle::smooth_rounded_rect_path;

/// Total float helper: non-finite values collapse to a deterministic fallback.
fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        fallback
    }
}

fn finite_or_f32(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        fallback
    }
}

// ---------------------------------------------------------------------------
// Descriptor
// ---------------------------------------------------------------------------

/// One launcher result row. All string fields are plain data; the paint side
/// never mutates them, so the same descriptor can be reused across frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherRow {
    /// Glyph drawn inside the accent icon tile (e.g. `"S"`, `"⌘"`).
    pub icon: String,
    /// Primary text tier.
    pub title: String,
    /// Secondary text tier.
    pub subtitle: String,
    /// Text carried by the category chip.
    pub category: String,
    /// Whether the selection pill is painted.
    pub selected: bool,
    /// Right-aligned shortcut hint (e.g. `"Cmd+,"`).
    pub shortcut: String,
}

impl LauncherRow {
    /// Build a row with all six descriptor fields. Rows start unselected.
    pub fn new(
        icon: impl Into<String>,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        category: impl Into<String>,
        shortcut: impl Into<String>,
    ) -> Self {
        Self {
            icon: icon.into(),
            title: title.into(),
            subtitle: subtitle.into(),
            category: category.into(),
            selected: false,
            shortcut: shortcut.into(),
        }
    }

    /// Fluent selection toggle.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl Default for LauncherRow {
    fn default() -> Self {
        Self::new("S", "Untitled", "", "", "")
    }
}

// ---------------------------------------------------------------------------
// Density presets
// ---------------------------------------------------------------------------

/// Physical metrics for one row. Public presets let a host pin density without
/// depending on a theme; [`LauncherRowMetrics::for_theme`] is what the paint
/// path uses so a theme's density reaches the geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LauncherRowMetrics {
    pub pad_x: f64,
    pub pad_y: f64,
    pub gap: f64,
    pub chip_pad: f64,
    pub icon_size: f64,
    pub icon_font: f32,
    pub title_font: f32,
    pub subtitle_font: f32,
    pub chip_font: f32,
    pub shortcut_font: f32,
    /// `0..=1` squircle smoothing used for pill / tile / chip corners.
    pub corner_smoothing: f32,
}

impl LauncherRowMetrics {
    pub fn compact() -> Self {
        Self {
            pad_x: 10.0,
            pad_y: 6.0,
            gap: 8.0,
            chip_pad: 6.0,
            icon_size: 28.0,
            icon_font: 13.0,
            title_font: 13.0,
            subtitle_font: 10.0,
            chip_font: 10.0,
            shortcut_font: 10.0,
            corner_smoothing: 0.6,
        }
    }

    pub fn standard() -> Self {
        Self {
            pad_x: 14.0,
            pad_y: 9.0,
            gap: 10.0,
            chip_pad: 8.0,
            icon_size: 34.0,
            icon_font: 16.0,
            title_font: 15.0,
            subtitle_font: 12.0,
            chip_font: 11.0,
            shortcut_font: 11.0,
            corner_smoothing: 0.6,
        }
    }

    pub fn comfortable() -> Self {
        Self {
            pad_x: 18.0,
            pad_y: 12.0,
            gap: 12.0,
            chip_pad: 10.0,
            icon_size: 42.0,
            icon_font: 20.0,
            title_font: 17.0,
            subtitle_font: 14.0,
            chip_font: 12.0,
            shortcut_font: 12.0,
            corner_smoothing: 0.6,
        }
    }

    pub fn for_density(density: UiDensity) -> Self {
        match density {
            UiDensity::Compact => Self::compact(),
            UiDensity::Standard => Self::standard(),
            UiDensity::Comfortable => Self::comfortable(),
        }
    }

    pub fn for_theme(theme: &Theme) -> Self {
        Self::for_density(theme.density)
    }

    /// Clamp every metric into a total, positive range so hostile callers can
    /// never leak NaN/infinity or negative geometry into the scene.
    fn sanitized(self) -> Self {
        let positive = |value: f64, fallback: f64| finite_or(value, fallback).max(0.0);
        let font = |value: f32, fallback: f32| finite_or_f32(value, fallback).max(1.0);
        Self {
            pad_x: positive(self.pad_x, 14.0),
            pad_y: positive(self.pad_y, 9.0),
            gap: positive(self.gap, 10.0),
            chip_pad: positive(self.chip_pad, 8.0),
            icon_size: positive(self.icon_size, 34.0).max(8.0),
            icon_font: font(self.icon_font, 16.0),
            title_font: font(self.title_font, 15.0),
            subtitle_font: font(self.subtitle_font, 12.0),
            chip_font: font(self.chip_font, 11.0),
            shortcut_font: font(self.shortcut_font, 11.0),
            corner_smoothing: finite_or_f32(self.corner_smoothing, 0.6).clamp(0.0, 1.0),
        }
    }
}

impl Default for LauncherRowMetrics {
    fn default() -> Self {
        Self::standard()
    }
}

// ---------------------------------------------------------------------------
// Pure geometry
// ---------------------------------------------------------------------------

/// Sub-rects computed from a row rect. Exposed so the pixel pin can verify that
/// the pill, icon, text, chip and shortcut land in the right places, and that a
/// changed layout is the only thing separating two frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LauncherRowLayout {
    pub pill: Rect,
    pub icon_tile: Rect,
    pub title: Rect,
    pub subtitle: Rect,
    pub category_chip: Rect,
    pub shortcut: Rect,
    pub metrics: LauncherRowMetrics,
}

/// Conservative width estimate used only to reserve the chip / shortcut slots.
/// Text itself is measured precisely by [`fit_text`] at paint time.
fn estimate_width(chars: usize, font_size: f32) -> f64 {
    (chars as f64) * (finite_or_f32(font_size, 11.0) as f64) * 0.72
}

fn line_height(font_size: f32) -> f64 {
    (f64::from(finite_or_f32(font_size, 12.0)) * 1.35).max(1.0)
}

/// Lay out one row inside `rect`. Returns `None` when the rect is too small to
/// hold a legible row; non-finite coordinates are sanitized first so a hostile
/// rect degrades deterministically instead of panicking.
pub fn launcher_row_layout(rect: Rect, metrics: LauncherRowMetrics) -> Option<LauncherRowLayout> {
    let m = metrics.sanitized();
    let x0 = finite_or(rect.x0, 0.0);
    let y0 = finite_or(rect.y0, 0.0);
    let x1 = finite_or(rect.x1, x0 + 320.0);
    let y1 = finite_or(rect.y1, y0 + 56.0);
    let (x0, x1) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    let (y0, y1) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    if x1 - x0 < 120.0 || y1 - y0 < 28.0 {
        return None;
    }

    // The selection pill is inset a hair so its stroke is not clipped by the
    // caller's rect. A half-height radius makes it a true pill.
    let pill = Rect::new(x0 + 2.0, y0 + 1.0, x1 - 2.0, y1 - 1.0);
    if pill.width() < 80.0 || pill.height() < 20.0 {
        return None;
    }
    let center_y = (pill.y0 + pill.y1) * 0.5;

    let tile_size = m.icon_size.min(pill.height() - 2.0 * m.pad_y).max(8.0);
    let tile_x = pill.x0 + m.pad_x;
    let tile_y = center_y - tile_size * 0.5;
    let icon_tile = Rect::new(tile_x, tile_y, tile_x + tile_size, tile_y + tile_size);

    let shortcut_w = estimate_width(6, m.shortcut_font) + 2.0 * m.chip_pad;
    let chip_w = estimate_width(4, m.chip_font) + 2.0 * m.chip_pad;
    let shortcut_h = line_height(m.shortcut_font);
    let chip_h = (line_height(m.chip_font) + m.pad_y * 0.5).min(pill.height() - 2.0);

    let right = pill.x1 - m.pad_x;
    let shortcut = Rect::new(
        right - shortcut_w,
        center_y - shortcut_h * 0.5,
        right,
        center_y + shortcut_h * 0.5,
    );
    let chip_right = shortcut.x0 - m.gap;
    let category_chip = Rect::new(
        chip_right - chip_w,
        center_y - chip_h * 0.5,
        chip_right,
        center_y + chip_h * 0.5,
    );

    let content_x = icon_tile.x1 + m.gap;
    let content_right = category_chip.x0 - m.gap;
    if content_right - content_x < 24.0 {
        return None;
    }

    let title_h = line_height(m.title_font);
    let subtitle_h = line_height(m.subtitle_font);
    let text_y0 = center_y - (title_h + subtitle_h) * 0.5;
    let title = Rect::new(content_x, text_y0, content_right, text_y0 + title_h);
    let subtitle = Rect::new(content_x, title.y1, content_right, title.y1 + subtitle_h);

    Some(LauncherRowLayout {
        pill,
        icon_tile,
        title,
        subtitle,
        category_chip,
        shortcut,
        metrics: m,
    })
}

// ---------------------------------------------------------------------------
// Text raster (mirrors the cosmic-text pattern in app::canvas_text)
// ---------------------------------------------------------------------------

struct TextEngine {
    font_system: FontSystem,
    swash_cache: SwashCache,
}

impl TextEngine {
    fn new() -> Self {
        Self {
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
        }
    }
}

thread_local! {
    /// One shaping engine per thread keeps system-font scanning off the paint
    /// path while staying wasm-safe (no threads / no `Mutex` required).
    static TEXT_ENGINE: RefCell<TextEngine> = RefCell::new(TextEngine::new());
}

fn shaped_width(text: &str, font_size_px: f32) -> f64 {
    if text.is_empty() || !font_size_px.is_finite() || font_size_px <= 0.0 {
        return 0.0;
    }
    TEXT_ENGINE.with(|cell| {
        let engine = &mut *cell.borrow_mut();
        let font_system = &mut engine.font_system;
        let line_height = font_size_px * 1.35;
        let mut buffer = Buffer::new(font_system, Metrics::new(font_size_px, line_height));
        buffer.set_size(Some(16_384.0), Some(line_height));
        let attrs = Attrs::new().family(Family::Name(DEFAULT_UI_FONT_FAMILY));
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(font_system, false);
        let width = buffer
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0_f32, f32::max);
        if width.is_finite() {
            f64::from(width)
        } else {
            0.0
        }
    })
}

fn rasterize_line(text: &str, font_size_px: f32, color: [u8; 4]) -> Option<(u32, u32, Vec<u8>)> {
    if text.is_empty() || !font_size_px.is_finite() || font_size_px <= 0.0 {
        return None;
    }
    TEXT_ENGINE.with(|cell| {
        let engine = &mut *cell.borrow_mut();
        let TextEngine {
            font_system,
            swash_cache,
        } = engine;
        let line_height = font_size_px * 1.35;
        let mut buffer = Buffer::new(font_system, Metrics::new(font_size_px, line_height));
        buffer.set_size(Some(16_384.0), Some(line_height));
        let attrs = Attrs::new().family(Family::Name(DEFAULT_UI_FONT_FAMILY));
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(font_system, false);
        let shaped = buffer
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0_f32, f32::max);
        if !(shaped.is_finite() && shaped > 0.0) {
            return None;
        }
        // Clamp the allocation so a pathological string cannot exhaust memory.
        let width = shaped.ceil().max(1.0).min(8_192.0) as u32;
        let height = line_height.ceil().max(1.0).min(256.0) as u32;
        let mut pixels = vec![0u8; (width as usize) * (height as usize) * 4];
        buffer.draw(
            font_system,
            swash_cache,
            TextColor::rgba(color[0], color[1], color[2], color[3]),
            |pixel_x, pixel_y, glyph_width, glyph_height, pixel_color| {
                let [r, g, b, a] = pixel_color.as_rgba();
                for dy in 0..glyph_height {
                    for dx in 0..glyph_width {
                        let target_x = pixel_x + dx as i32;
                        let target_y = pixel_y + dy as i32;
                        if target_x < 0 || target_y < 0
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
        if pixels.iter().all(|&byte| byte == 0) {
            return None;
        }
        Some((width, height, pixels))
    })
}

/// Elide `text` with a trailing ellipsis until it fits `max_width` physical
/// pixels. Uses the same shaper as the raster path so measurement matches ink.
fn fit_text(text: &str, max_width: f64, font_size: f32) -> String {
    if text.is_empty() {
        return String::new();
    }
    let max_width = finite_or(max_width, 0.0).max(0.0);
    if shaped_width(text, font_size) <= max_width {
        return text.to_owned();
    }
    const ELLIPSIS: &str = "…";
    let total = text.chars().count();
    let (mut lo, mut hi) = (0usize, total);
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        let prefix: String = text.chars().take(mid).collect();
        let trial = format!("{prefix}{ELLIPSIS}");
        if shaped_width(&trial, font_size) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let prefix: String = text.chars().take(lo).collect();
    format!("{prefix}{ELLIPSIS}")
}

fn draw_line(scene: &mut Scene, text: &str, x: f64, y: f64, font_size: f32, color: Color) {
    if text.is_empty() {
        return;
    }
    let rgba = color.to_rgba8();
    let Some((width, height, pixels)) =
        rasterize_line(text, font_size, [rgba.r, rgba.g, rgba.b, rgba.a])
    else {
        return;
    };
    let image = ImageData {
        data: Blob::new(Arc::new(pixels.into_boxed_slice())),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    };
    let transform = Affine::translate((finite_or(x, 0.0), finite_or(y, 0.0)));
    scene.draw_image(&ImageBrush::new(image), transform);
}

fn centered_y(box_rect: Rect, font_size: f32) -> f64 {
    box_rect.y0 + (box_rect.height() - line_height(font_size)) * 0.5
}

/// Pill outline: the accent at a higher alpha than the translucent fill so the
/// selected state stays legible against both light and dark themes.
fn pill_border(theme: &Theme) -> Color {
    let rgba = theme.accent.to_rgba8();
    Color::from_rgba8(rgba.r, rgba.g, rgba.b, 200)
}

// ---------------------------------------------------------------------------
// Paint adapter
// ---------------------------------------------------------------------------

/// Paint one launcher result row into `scene` over `rect`.
///
/// The only state-dependent visual difference is `row.selected` (the pill);
/// every other element is shared, which is what makes the offscreen pin
/// discriminating. Degenerate / non-finite rects are a no-op rather than a
/// panic.
pub fn paint_launcher_row(scene: &mut Scene, rect: Rect, row: &LauncherRow, theme: &Theme) {
    let Some(layout) = launcher_row_layout(rect, LauncherRowMetrics::for_theme(theme)) else {
        return;
    };
    let m = layout.metrics;

    // 1. Selection pill: squircle fill + crisp accent outline.
    if row.selected {
        let pill = layout.pill;
        let path = smooth_rounded_rect_path(
            pill.x0,
            pill.y0,
            pill.x1,
            pill.y1,
            pill.height() * 0.5,
            m.corner_smoothing,
        );
        scene.fill(Fill::NonZero, Affine::IDENTITY, theme.selection, None, &path);
        scene.stroke(
            &Stroke::new(1.5),
            Affine::IDENTITY,
            pill_border(theme),
            None,
            &path,
        );
    }

    // 2. Accent icon tile + centered glyph.
    let tile = layout.icon_tile;
    let tile_path = smooth_rounded_rect_path(
        tile.x0,
        tile.y0,
        tile.x1,
        tile.y1,
        tile.width() * 0.28,
        m.corner_smoothing,
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        if row.selected {
            theme.accent_hover
        } else {
            theme.accent
        },
        None,
        &tile_path,
    );
    let icon = fit_text(&row.icon, tile.width() - 4.0, m.icon_font);
    let icon_w = shaped_width(&icon, m.icon_font);
    draw_line(
        scene,
        &icon,
        tile.x0 + (tile.width() - icon_w) * 0.5,
        centered_y(tile, m.icon_font),
        m.icon_font,
        theme.accent_text,
    );

    // 3. Text tiers: primary title above secondary subtitle.
    let title = fit_text(&row.title, layout.title.width(), m.title_font);
    draw_line(
        scene,
        &title,
        layout.title.x0,
        centered_y(layout.title, m.title_font),
        m.title_font,
        theme.text,
    );
    let subtitle = fit_text(&row.subtitle, layout.subtitle.width(), m.subtitle_font);
    draw_line(
        scene,
        &subtitle,
        layout.subtitle.x0,
        centered_y(layout.subtitle, m.subtitle_font),
        m.subtitle_font,
        theme.secondary_text,
    );

    // 4. Category chip.
    let chip = layout.category_chip;
    let chip_path = smooth_rounded_rect_path(
        chip.x0,
        chip.y0,
        chip.x1,
        chip.y1,
        chip.height() * 0.5,
        m.corner_smoothing,
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        theme.secondary_button,
        None,
        &chip_path,
    );
    let category = fit_text(&row.category, chip.width() - 2.0 * m.chip_pad, m.chip_font);
    let category_w = shaped_width(&category, m.chip_font);
    draw_line(
        scene,
        &category,
        chip.x0 + (chip.width() - category_w) * 0.5,
        centered_y(chip, m.chip_font),
        m.chip_font,
        theme.secondary_button_text,
    );

    // 5. Right-aligned shortcut hint.
    let shortcut = fit_text(&row.shortcut, layout.shortcut.width(), m.shortcut_font);
    let shortcut_w = shaped_width(&shortcut, m.shortcut_font);
    draw_line(
        scene,
        &shortcut,
        layout.shortcut.x1 - shortcut_w,
        centered_y(layout.shortcut, m.shortcut_font),
        m.shortcut_font,
        theme.secondary_text,
    );
}

// ---------------------------------------------------------------------------
// GPU-free unit pins
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_carries_all_six_fields() {
        let row = LauncherRow::new("S", "Open Settings", "Preferences", "System", "Cmd+,");
        assert!(!row.selected);
        let row = row.selected(true);
        assert_eq!(row.icon, "S");
        assert_eq!(row.title, "Open Settings");
        assert_eq!(row.subtitle, "Preferences");
        assert_eq!(row.category, "System");
        assert_eq!(row.shortcut, "Cmd+,");
        assert!(row.selected);
        assert_eq!(LauncherRow::default().title, "Untitled");
    }

    #[test]
    fn density_presets_are_monotone() {
        let presets = [
            LauncherRowMetrics::compact(),
            LauncherRowMetrics::standard(),
            LauncherRowMetrics::comfortable(),
        ];
        for pair in presets.windows(2) {
            let (small, large) = (pair[0], pair[1]);
            assert!(small.pad_x < large.pad_x);
            assert!(small.pad_y < large.pad_y);
            assert!(small.icon_size < large.icon_size);
            assert!(small.title_font < large.title_font);
            assert!(small.subtitle_font < large.subtitle_font);
        }
        assert_eq!(
            LauncherRowMetrics::for_density(UiDensity::Standard),
            LauncherRowMetrics::standard()
        );
    }

    #[test]
    fn layout_orders_parts_and_sanitizes_hostile_rects() {
        let rect = Rect::new(8.0, 8.0, 392.0, 72.0);
        let compact = launcher_row_layout(rect, LauncherRowMetrics::compact()).unwrap();
        let comfy = launcher_row_layout(rect, LauncherRowMetrics::comfortable()).unwrap();
        assert!(compact.icon_tile.width() < comfy.icon_tile.width());
        for row in [compact, comfy] {
            assert!(row.icon_tile.x0 >= row.pill.x0);
            assert!(row.title.x0 >= row.icon_tile.x1);
            assert!(row.subtitle.y0 >= row.title.y1);
            assert!(row.category_chip.x1 <= row.shortcut.x0);
            assert!(row.shortcut.x1 <= row.pill.x1);
        }
        // Non-finite coordinates are repaired, not propagated.
        let nan = launcher_row_layout(
            Rect::new(f64::NAN, f64::NAN, f64::INFINITY, f64::NAN),
            LauncherRowMetrics::standard(),
        );
        assert!(nan.is_some());
        assert!(nan.unwrap().pill.width().is_finite());
        // Too small to lay out is a clean no-op.
        assert!(launcher_row_layout(
            Rect::new(0.0, 0.0, 4.0, 4.0),
            LauncherRowMetrics::standard()
        )
        .is_none());
    }

    #[test]
    fn paint_is_finite_safe_on_degenerate_input() {
        let theme = Theme::dark();
        let row = LauncherRow::new("S", "Title", "Subtitle", "Cat", "Cmd+1").selected(true);
        let mut scene = Scene::new();
        paint_launcher_row(
            &mut scene,
            Rect::new(f64::NAN, f64::INFINITY, f64::NAN, f64::NEG_INFINITY),
            &row,
            &theme,
        );
        paint_launcher_row(
            &mut scene,
            Rect::new(0.0, 0.0, 0.0, 0.0),
            &LauncherRow::default(),
            &Theme::light(),
        );
        let hostile = LauncherRowMetrics {
            pad_x: f64::NAN,
            icon_size: f64::INFINITY,
            title_font: f32::NAN,
            corner_smoothing: f32::INFINITY,
            ..LauncherRowMetrics::standard()
        }
        .sanitized();
        assert!(hostile.pad_x.is_finite() && hostile.icon_size.is_finite());
        assert!(hostile.title_font.is_finite() && hostile.corner_smoothing <= 1.0);
    }
}
