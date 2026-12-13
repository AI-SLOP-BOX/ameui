use super::*;

pub(super) struct CanvasTextSystem {
    scale_cx: swash::scale::ScaleContext,
    loaded_fonts: usize,
    pub(super) parley_font_cx: parley::FontContext,
    pub(super) parley_layout_cx: parley::LayoutContext<[u8; 4]>,
}

impl CanvasTextSystem {
    pub(super) fn new() -> Self {
        let mut parley_font_cx = parley::FontContext::default();
        crate::parley_raster::seed_fallback_font_if_empty(&mut parley_font_cx);
        Self {
            scale_cx: swash::scale::ScaleContext::new(),
            loaded_fonts: 0,
            parley_font_cx,
            parley_layout_cx: parley::LayoutContext::new(),
        }
    }

    /// Appends any app fonts not yet loaded. Font data arrives in registration
    /// order, so a count check is enough to stay incremental.
    pub(super) fn ensure_fonts(&mut self, fonts: &[&[u8]]) {
        while self.loaded_fonts < fonts.len() {
            let data = fonts[self.loaded_fonts];
            self.parley_font_cx
                .collection
                .register_fonts(data.to_vec().into(), None);
            self.loaded_fonts += 1;
        }
    }

    fn measure_parley(
        &mut self,
        text: &str,
        font_size_px: f32,
        family: Option<&str>,
    ) -> (u32, u32) {
        if text.is_empty() || !font_size_px.is_finite() || font_size_px <= 0.0 {
            return (0, 0);
        }
        let mut builder =
            self.parley_layout_cx
                .ranged_builder(&mut self.parley_font_cx, text, 1.0, true);
        if let Some(family_name) = family {
            builder.push_default(parley::style::FontFamily::named(family_name));
        } else {
            builder.push_default(parley::style::FontFamily::named(
                crate::widgets::DEFAULT_UI_FONT_FAMILY,
            ));
        }
        builder.push_default(parley::style::StyleProperty::FontSize(font_size_px));
        let mut layout = builder.build(text);
        layout.break_all_lines(None);
        let width = layout.width().ceil().max(1.0) as u32;
        let line_height = font_size_px * 1.35;
        let height = line_height.ceil().max(1.0) as u32;
        (width, height)
    }
}

pub(super) fn canvas_text_system() -> &'static Mutex<CanvasTextSystem> {
    /// Shared shaping state for host Canvas text drawing. One font system per
    /// process keeps system-font scanning off the frame path; app-registered
    /// fonts are loaded into it alongside the system database.
    static SHARED: OnceLock<Mutex<CanvasTextSystem>> = OnceLock::new();
    SHARED.get_or_init(|| Mutex::new(CanvasTextSystem::new()))
}

/// Shapes and rasterizes one unwrapped text line into straight-alpha RGBA8
/// pixels at the given physical font size. Returns
/// `(width_px, height_px, pixels)`, or `None` for empty or unpainted input.
pub(crate) fn rasterize_canvas_text(
    text: &str,
    font_size_px: f32,
    color: [u8; 4],
    family: Option<&str>,
) -> Option<(u32, u32, Vec<u8>)> {
    if text.is_empty() || !font_size_px.is_finite() || font_size_px <= 0.0 {
        return None;
    }
    let mut shared = canvas_text_system()
        .lock()
        .expect("canvas text system lock must not be poisoned");
    let CanvasTextSystem {
        scale_cx,
        parley_font_cx,
        parley_layout_cx,
        ..
    } = &mut *shared;
    let line_height = font_size_px * 1.35;
    let mut builder = parley_layout_cx.ranged_builder(parley_font_cx, text, 1.0, true);
    if let Some(family_name) = family {
        builder.push_default(parley::style::FontFamily::named(family_name));
    } else {
        builder.push_default(parley::style::FontFamily::named(
            crate::widgets::DEFAULT_UI_FONT_FAMILY,
        ));
    }
    builder.push_default(parley::style::StyleProperty::FontSize(font_size_px));
    builder.push_default(parley::style::StyleProperty::LineHeight(
        parley::style::LineHeight::Absolute(line_height),
    ));
    builder.push_default(parley::style::StyleProperty::Brush(color));
    let mut layout = builder.build(text);
    layout.break_all_lines(None);
    let shaped_width = layout.width();
    if !(shaped_width.is_finite() && shaped_width > 0.0) {
        return None;
    }
    let width = shaped_width.ceil().max(1.0) as u32;
    let height = line_height.ceil().max(1.0) as u32;
    if u64::from(width).saturating_mul(u64::from(height)) > 16 * 1024 * 1024 {
        return None;
    }
    let pixels = crate::parley_raster::rasterize_layout_rgba(
        &layout, scale_cx, width, height, 0.0, 0.0, None,
    )?;
    // Fully transparent rasters mean the text shaped but painted nothing.
    if pixels.iter().all(|&byte| byte == 0) {
        return None;
    }
    Some((width, height, pixels))
}

/// Measures one unwrapped text line without rasterizing it. Returns
/// `(width_px, height_px)` in physical pixels for the given physical size.
/// `family` must match the rasterize call so measurement fits the glyphs.
pub(crate) fn measure_canvas_text(
    text: &str,
    font_size_px: f32,
    family: Option<&str>,
) -> (u32, u32) {
    if text.is_empty() || !font_size_px.is_finite() || font_size_px <= 0.0 {
        return (0, 0);
    }
    let mut shared = canvas_text_system()
        .lock()
        .expect("canvas text system lock must not be poisoned");
    shared.measure_parley(text, font_size_px, family)
}

/// Elides `text` with a trailing `…` to fit `max_width_px` physical pixels,
/// using the same shaping as `rasterize_canvas_text`. Binary-searches char
/// boundaries for the longest fitting prefix; returns the text unchanged
/// when it fits and at least `…` when even the ellipsis alone is too wide.
#[allow(dead_code)]
pub(crate) fn elide_canvas_text(
    text: &str,
    max_width_px: f32,
    font_size_px: f32,
    family: Option<&str>,
) -> String {
    elide_canvas_text_with_overflow(
        text,
        max_width_px,
        font_size_px,
        family,
        crate::view::TextOverflow::Ellipsis,
    )
}

pub(crate) fn elide_canvas_text_with_overflow(
    text: &str,
    max_width_px: f32,
    font_size_px: f32,
    family: Option<&str>,
    overflow: crate::view::TextOverflow,
) -> String {
    if text.is_empty() || !max_width_px.is_finite() || max_width_px <= 0.0 {
        return String::new();
    }
    if f64::from(measure_canvas_text(text, font_size_px, family).0) <= f64::from(max_width_px) {
        return text.to_owned();
    }
    match overflow {
        crate::view::TextOverflow::Visible => text.to_owned(),
        crate::view::TextOverflow::Clip => {
            let fits = |count: usize| -> bool {
                let prefix: String = text.chars().take(count).collect();
                f64::from(measure_canvas_text(&prefix, font_size_px, family).0)
                    <= f64::from(max_width_px)
            };
            let total = text.chars().count();
            let (mut lo, mut hi) = (0usize, total);
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                if fits(mid) {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            text.chars().take(lo).collect()
        }
        crate::view::TextOverflow::Ellipsis => {
            let fits = |count: usize| -> bool {
                let prefix: String = text.chars().take(count).collect();
                let trial = format!("{prefix}…");
                f64::from(measure_canvas_text(&trial, font_size_px, family).0)
                    <= f64::from(max_width_px)
            };
            let total = text.chars().count();
            let (mut lo, mut hi) = (0usize, total);
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                if fits(mid) {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            let prefix: String = text.chars().take(lo).collect();
            format!("{prefix}…")
        }
        crate::view::TextOverflow::StartEllipsis => {
            let fits = |count: usize| -> bool {
                let suffix: String = text
                    .chars()
                    .rev()
                    .take(count)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let trial = format!("…{suffix}");
                f64::from(measure_canvas_text(&trial, font_size_px, family).0)
                    <= f64::from(max_width_px)
            };
            let total = text.chars().count();
            let (mut lo, mut hi) = (0usize, total);
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                if fits(mid) {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            let suffix: String = text
                .chars()
                .rev()
                .take(lo)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            format!("…{suffix}")
        }
        crate::view::TextOverflow::CenterEllipsis => {
            let fits = |count: usize| -> bool {
                let head_len = count / 2;
                let tail_len = count - head_len;
                let head: String = text.chars().take(head_len).collect();
                let tail: String = text
                    .chars()
                    .rev()
                    .take(tail_len)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let trial = format!("{head}…{tail}");
                f64::from(measure_canvas_text(&trial, font_size_px, family).0)
                    <= f64::from(max_width_px)
            };
            let total = text.chars().count();
            let (mut lo, mut hi) = (0usize, total);
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                if fits(mid) {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            let head_len = lo / 2;
            let tail_len = lo - head_len;
            let head: String = text.chars().take(head_len).collect();
            let tail: String = text
                .chars()
                .rev()
                .take(tail_len)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            format!("{head}…{tail}")
        }
    }
}
