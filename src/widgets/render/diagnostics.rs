use super::*;

/// Glyph-ink diagnostics for one plain text node, measured in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextRasterDiagnostics {
    pub raster_size: [u32; 2],
    pub ink_pixels: u64,
    pub clipped_pixels: u64,
    /// Number of `.notdef` (glyph_id == 0) glyphs shaped for this text node.
    pub missing_glyphs: u64,
    /// Maximum raster overflow past the text image edges, ordered left, top,
    /// right, bottom. `None` means no glyph ink was clipped.
    pub clipped_bounds_px: Option<[u32; 4]>,
    /// Alpha-weighted visible glyph center inside the text raster.
    pub ink_centroid_px: Option<[f32; 2]>,
    /// Visible glyph center minus the raster center; zero means centered.
    pub ink_center_delta_px: Option<[f32; 2]>,
}

const TEXT_INK_CENTER_CACHE_MAX: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TextInkCenterKey {
    text: String,
    font_family: Option<String>,
    font_size_bits: u32,
    width_px: u32,
    height_px: u32,
    layout_width_bits: u32,
}

thread_local! {
    static TEXT_INK_CENTER_CACHE: std::cell::RefCell<
        std::collections::HashMap<TextInkCenterKey, Option<[f32; 2]>>
    > = std::cell::RefCell::new(std::collections::HashMap::new());
}

impl WidgetRenderer {
    /// Alpha-weighted glyph ink center minus the raster center for a plain
    /// string. The paint path uses this to center visible ink, not the
    /// invisible advance box, inside a button/row label.
    pub(crate) fn text_ink_center_delta(
        &mut self,
        text: &str,
        font_size: f32,
        width: f32,
        height: f32,
    ) -> Option<[f32; 2]> {
        if text.trim().is_empty() || !(width > 0.0 && height > 0.0) {
            return None;
        }
        let scale = self.scale_factor;
        let font_size = (font_size * scale).max(1.0);
        let w = (width * scale).ceil().max(1.0) as u32;
        let h = (height * scale).ceil().max(font_size) as u32;
        if u64::from(w) * u64::from(h) > 16 * 1024 * 1024 {
            return None;
        }
        let font_family = self.font_family.clone();
        let layout_width = (width * scale).max(1.0);
        let cache_key = TextInkCenterKey {
            text: text.to_owned(),
            font_family: font_family.clone(),
            font_size_bits: font_size.to_bits(),
            width_px: w,
            height_px: h,
            layout_width_bits: layout_width.to_bits(),
        };
        if let Some(cached) =
            TEXT_INK_CENTER_CACHE.with(|cache| cache.borrow().get(&cache_key).copied())
        {
            return cached;
        }
        let mut builder =
            self.parley_layout_cx
                .ranged_builder(&mut self.parley_font_cx, text, 1.0, true);
        builder.push_default(parley::style::FontFamily::named(
            font_family.as_deref().unwrap_or(DEFAULT_UI_FONT_FAMILY),
        ));
        builder.push_default(parley::style::StyleProperty::FontSize(font_size));
        builder.push_default(parley::style::StyleProperty::LineHeight(
            parley::style::LineHeight::Absolute(font_size * 1.35),
        ));
        builder.push_default(parley::style::StyleProperty::OverflowWrap(
            parley::style::OverflowWrap::BreakWord,
        ));
        builder.push_default(parley::style::StyleProperty::Brush([255, 255, 255, 255]));
        let mut layout = builder.build(text);
        layout.break_all_lines(Some(layout_width));
        let (mut weight, mut sy) = (0f64, 0f64);
        let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
        crate::parley_raster::for_each_layout_pixel(
            &layout,
            &mut self.scale_cx,
            0.0,
            0.0,
            None,
            |sample_x, sample_y, [_, _, _, alpha]| {
                let weight_i = f64::from(alpha);
                if weight_i <= 0.0 {
                    return;
                }
                weight += weight_i;
                let left = f64::from(sample_x);
                min_x = min_x.min(left);
                max_x = max_x.max(left + 1.0);
                sy += weight_i * (f64::from(sample_y) + 0.5);
            },
        );
        let result = (weight > 0.0 && min_x.is_finite() && max_x.is_finite()).then(|| {
            [
                ((min_x + max_x) * 0.5) as f32 - w as f32 * 0.5,
                (sy / weight) as f32 - h as f32 * 0.5,
            ]
        });
        TEXT_INK_CENTER_CACHE.with(|cache| {
            let mut map = cache.borrow_mut();
            if map.len() >= TEXT_INK_CENTER_CACHE_MAX {
                map.clear();
            }
            map.insert(cache_key, result);
        });
        result
    }

    /// Measures glyph ink for a plain text node against its painted bounds:
    /// ink pixel count, clipped ink, and the alpha-weighted visible center.
    /// Used by headless measurement reports to catch clipped or off-center
    /// text without opening a window or reading GPU output back.
    pub(crate) fn diagnose_text_raster(
        &mut self,
        node: &crate::view::ViewNode,
        bounds: [f32; 4],
    ) -> Option<TextRasterDiagnostics> {
        let (text, font_size, layout_width, single_line_centered) = match &node.kind {
            crate::view::ViewKind::Text(text) | crate::view::ViewKind::SelectableText(text) => {
                (text.clone(), self.theme.body_font_size, bounds[2], false)
            }
            crate::view::ViewKind::Title(text) => {
                (text.clone(), self.theme.title_font_size, bounds[2], false)
            }
            crate::view::ViewKind::Caption(text) => {
                (text.clone(), self.theme.caption_font_size, bounds[2], false)
            }
            crate::view::ViewKind::TextSized { text, size, .. }
            | crate::view::ViewKind::TextWeighted { text, size, .. } => {
                (text.clone(), *size as f32, bounds[2], false)
            }
            crate::view::ViewKind::Button {
                label,
                icon_name,
                swatch_color,
                size,
                ..
            } => {
                let is_icon_only = icon_name.is_some()
                    && (label.is_empty() || icon_name.as_deref() == Some(label.as_str()));
                if is_icon_only || swatch_color.is_some() || !node.children.is_empty() {
                    return None;
                }
                let button_font_size = match size {
                    crate::view::ButtonSize::Small => self.theme.body_font_size * 0.75,
                    crate::view::ButtonSize::Regular => self.theme.body_font_size * 0.875,
                    crate::view::ButtonSize::Large => self.theme.body_font_size,
                };
                let icon_reserve = if icon_name.is_some() {
                    let logical_icon_size = (bounds[3] * 0.58)
                        .clamp(15.0, 24.0)
                        .min(bounds[2].max(0.0))
                        .min(bounds[3].max(0.0));
                    logical_icon_size + 8.0
                } else {
                    0.0
                };
                (
                    label.clone(),
                    button_font_size,
                    (bounds[2] - icon_reserve).max(1.0),
                    true,
                )
            }
            crate::view::ViewKind::Checkbox { label, .. }
            | crate::view::ViewKind::Switch { label, .. } => {
                (label.clone(), self.theme.body_font_size, bounds[2], false)
            }
            crate::view::ViewKind::TextField {
                value,
                placeholder,
                password,
                leading_icon,
                ..
            } => {
                let is_focused = self.focused_text_field_identity() == Some(&node.identity);
                let live = if is_focused {
                    self.focused_text_value().unwrap_or_else(|| value.clone())
                } else {
                    value.clone()
                };
                let preedit = if is_focused {
                    self.focused_field()
                        .map(|f| f.editor.get().preedit)
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let raw = if !live.is_empty() || !preedit.is_empty() {
                    let combined = format!("{live}{preedit}");
                    if *password
                        && !is_focused
                            .then(|| {
                                self.focused_field()
                                    .map(|f| f.editor.get().password_revealed)
                            })
                            .flatten()
                            .unwrap_or(false)
                    {
                        crate::widgets::mask_password_value(&combined)
                    } else {
                        combined
                    }
                } else {
                    placeholder.clone()
                };
                let cw = crate::view::text_field_content_width(bounds[2], leading_icon.as_deref());
                (raw, self.theme.body_font_size, cw.max(1.0), false)
            }
            crate::view::ViewKind::TextArea {
                value, placeholder, ..
            } => {
                let is_focused = self.focused_text_field_identity() == Some(&node.identity);
                let live = if is_focused {
                    self.focused_text_value().unwrap_or_else(|| value.clone())
                } else {
                    value.clone()
                };
                let preedit = if is_focused {
                    self.focused_field()
                        .map(|f| f.editor.get().preedit)
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let raw = if !live.is_empty() || !preedit.is_empty() {
                    format!("{live}{preedit}")
                } else {
                    placeholder.clone()
                };
                (
                    raw,
                    self.theme.body_font_size,
                    (bounds[2] - 24.0).max(1.0),
                    false,
                )
            }
            _ => return None,
        };
        if text.trim().is_empty()
            || !(bounds[2] > 0.0 && bounds[3] > 0.0)
            || (text == "\u{2026}" && bounds[2] <= 2.0)
        {
            return None;
        }
        let scale = self.scale_factor;
        let font_size = (font_size * scale).max(1.0);
        let width = (layout_width * scale).ceil().max(1.0) as u32;
        let height = (bounds[3] * scale).ceil().max(font_size) as u32;
        const MAX_CENTROID_PIXELS: u64 = 16 * 1024 * 1024;
        if u64::from(width) * u64::from(height) > MAX_CENTROID_PIXELS {
            return None;
        }
        let mut ink_pixels = 0u64;
        let mut clipped_pixels = 0u64;
        let mut clipped_left = u32::MAX;
        let mut clipped_top = u32::MAX;
        let mut clipped_right = 0u32;
        let mut clipped_bottom = 0u32;
        let mut total_weight = 0f64;
        let mut weighted_x = 0f64;
        let mut weighted_y = 0f64;
        let font_family = self.font_family.clone();
        let mut builder =
            self.parley_layout_cx
                .ranged_builder(&mut self.parley_font_cx, &text, 1.0, true);
        builder.push_default(parley::style::FontFamily::named(
            font_family.as_deref().unwrap_or(DEFAULT_UI_FONT_FAMILY),
        ));
        builder.push_default(parley::style::StyleProperty::FontSize(font_size));
        builder.push_default(parley::style::StyleProperty::LineHeight(
            parley::style::LineHeight::Absolute(font_size * 1.35),
        ));
        builder.push_default(parley::style::StyleProperty::OverflowWrap(
            if single_line_centered {
                parley::style::OverflowWrap::Normal
            } else {
                parley::style::OverflowWrap::BreakWord
            },
        ));
        builder.push_default(parley::style::StyleProperty::Brush([255, 255, 255, 255]));
        let mut layout = builder.build(&text);
        layout.break_all_lines(if single_line_centered {
            None
        } else {
            Some((layout_width * scale).max(1.0))
        });
        let mut missing_glyphs = layout
            .lines()
            .flat_map(|line| line.items())
            .filter_map(|item| match item {
                parley::PositionedLayoutItem::GlyphRun(run) => Some(run),
                _ => None,
            })
            .flat_map(|run| run.glyphs().collect::<Vec<_>>())
            .filter(|glyph| glyph.id == 0)
            .count() as u64;
        let (offset_x, offset_y) = if single_line_centered {
            (
                ((width as f32 - layout.width()) * 0.5).max(0.0),
                ((height as f32 - layout.height()) * 0.5).max(0.0),
            )
        } else {
            (0.0, 0.0)
        };
        crate::parley_raster::for_each_layout_pixel(
            &layout,
            &mut self.scale_cx,
            -offset_x,
            -offset_y,
            None,
            |sample_x, sample_y, [_, _, _, alpha]| {
                if alpha == 0 {
                    return;
                }
                ink_pixels += 1;
                if sample_x < 0
                    || sample_y < 0
                    || sample_x >= width as i32
                    || sample_y >= height as i32
                {
                    clipped_pixels += 1;
                    let cx = sample_x.clamp(0, width as i32) as u32;
                    let cy = sample_y.clamp(0, height as i32) as u32;
                    clipped_left = clipped_left.min(cx);
                    clipped_top = clipped_top.min(cy);
                    clipped_right = clipped_right.max(cx);
                    clipped_bottom = clipped_bottom.max(cy);
                }
                let weight = f64::from(alpha);
                total_weight += weight;
                weighted_x += weight * (f64::from(sample_x) + 0.5);
                weighted_y += weight * (f64::from(sample_y) + 0.5);
            },
        );
        let clipped_bounds_px = (clipped_pixels > 0).then(|| {
            [
                clipped_left.min(width),
                clipped_top.min(height),
                clipped_right.min(width),
                clipped_bottom.min(height),
            ]
        });
        let ink_centroid_px = (total_weight > 0.0).then(|| {
            [
                (weighted_x / total_weight) as f32,
                (weighted_y / total_weight) as f32,
            ]
        });
        let ink_center_delta_px = ink_centroid_px.map(|center| {
            [
                center[0] - width as f32 * 0.5,
                center[1] - height as f32 * 0.5,
            ]
        });
        if !text.trim().is_empty() && ink_pixels == 0 && missing_glyphs == 0 {
            // Non-whitespace text that produces zero rasterized ink is blank to the user.
            missing_glyphs = 1;
        }
        Some(TextRasterDiagnostics {
            raster_size: [width, height],
            ink_pixels,
            clipped_pixels,
            missing_glyphs,
            clipped_bounds_px,
            ink_centroid_px,
            ink_center_delta_px,
        })
    }
}

#[cfg(test)]
mod swatch_diagnostic_tests {
    use super::*;
    use crate::view::{ButtonView, View};

    #[test]
    fn color_swatch_button_skips_text_raster_diagnostics() {
        let tree = View::Button(
            ButtonView::new("Color #f39c29")
                .small()
                .action_id("pick_color")
                .action_value("#f39c29")
                .color_swatch("#f39c29", false),
        )
        .build()
        .expect("swatch tree builds")
        .tree;
        let mut renderer = WidgetRenderer::new();
        assert!(
            renderer
                .diagnose_text_raster(&tree.root, [0.0, 0.0, 32.0, 32.0])
                .is_none()
        );
    }
}

/// Shared Parley layout default setup so diagnostics, measurement, and paint agree.
#[allow(dead_code)]
pub(crate) fn configure_parley_defaults(
    builder: &mut parley::RangedBuilder<'_, [u8; 4]>,
    font_family: &str,
    font_size: f32,
    line_height_px: f32,
) {
    builder.push_default(parley::style::FontFamily::named(font_family));
    builder.push_default(parley::style::StyleProperty::FontSize(font_size));
    builder.push_default(parley::style::StyleProperty::LineHeight(
        parley::style::LineHeight::Absolute(line_height_px),
    ));
}
