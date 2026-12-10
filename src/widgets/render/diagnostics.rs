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
        let font_size = (font_size * scale).round().max(1.0);
        let w = (width * scale).ceil().max(1.0) as u32;
        let h = (height * scale).ceil().max(font_size) as u32;
        if u64::from(w) * u64::from(h) > 16 * 1024 * 1024 {
            return None;
        }
        let attrs = ui_font_attrs_with(self.font_family.as_deref());
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * 1.35),
        );
        buffer.set_size(Some((width * scale).max(1.0)), Some(height * scale));
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        let (mut weight, mut sy) = (0f64, 0f64);
        let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
        buffer.draw(
            &mut self.font_system,
            &mut self.swash_cache,
            TextColor::rgba(255, 255, 255, 255),
            |sample_x, sample_y, run_width, run_height, sample_color| {
                let [_, _, _, alpha] = sample_color.as_rgba();
                let weight_i = f64::from(alpha);
                if weight_i <= 0.0 {
                    return;
                }
                weight += weight_i;
                let left = f64::from(sample_x);
                let right = left + f64::from(run_width);
                min_x = min_x.min(left);
                max_x = max_x.max(right);
                sy += weight_i * (f64::from(sample_y) + f64::from(run_height) * 0.5);
            },
        );
        (weight > 0.0 && min_x.is_finite() && max_x.is_finite()).then(|| {
            [
                ((min_x + max_x) * 0.5) as f32 - w as f32 * 0.5,
                (sy / weight) as f32 - h as f32 * 0.5,
            ]
        })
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
        let (text, font_size, layout_width) = match &node.kind {
            crate::view::ViewKind::Text(text) | crate::view::ViewKind::SelectableText(text) => {
                (text.clone(), self.theme.body_font_size, bounds[2])
            }
            crate::view::ViewKind::Title(text) => {
                (text.clone(), self.theme.title_font_size, bounds[2])
            }
            crate::view::ViewKind::Caption(text) => {
                (text.clone(), self.theme.caption_font_size, bounds[2])
            }
            crate::view::ViewKind::TextSized { text, size, .. }
            | crate::view::ViewKind::TextWeighted { text, size, .. } => {
                (text.clone(), *size as f32, bounds[2])
            }
            crate::view::ViewKind::Button { label, .. }
            | crate::view::ViewKind::Checkbox { label, .. }
            | crate::view::ViewKind::Switch { label, .. } => {
                (label.clone(), self.theme.body_font_size, bounds[2])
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
                (raw, self.theme.body_font_size, cw.max(1.0))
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
                (raw, self.theme.body_font_size, (bounds[2] - 24.0).max(1.0))
            }
            _ => return None,
        };
        if text.trim().is_empty() || !(bounds[2] > 0.0 && bounds[3] > 0.0) {
            return None;
        }
        let scale = self.scale_factor;
        let font_size = (font_size * scale).round().max(1.0);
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
        let attrs = ui_font_attrs_with(font_family.as_deref());
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * 1.35),
        );
        buffer.set_size(
            Some((layout_width * scale).max(1.0)),
            Some(bounds[3] * scale),
        );
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_text(&text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, true);
        let mut missing_glyphs = buffer
            .layout_runs()
            .flat_map(|run| run.glyphs.iter())
            .filter(|glyph| glyph.glyph_id == 0)
            .count() as u64;
        buffer.draw(
            &mut self.font_system,
            &mut self.swash_cache,
            TextColor::rgba(255, 255, 255, 255),
            |sample_x, sample_y, run_width, run_height, sample_color| {
                let [_, _, _, alpha] = sample_color.as_rgba();
                if alpha == 0 {
                    return;
                }
                let area = u64::from(run_width) * u64::from(run_height);
                ink_pixels += area;
                let left = i64::from(sample_x).max(0);
                let top = i64::from(sample_y).max(0);
                let right = (i64::from(sample_x) + i64::from(run_width)).min(i64::from(width));
                let bottom = (i64::from(sample_y) + i64::from(run_height)).min(i64::from(height));
                if right > left && bottom > top {
                    let visible = (u64::try_from(right - left).unwrap_or(0))
                        .saturating_mul(u64::try_from(bottom - top).unwrap_or(0));
                    if visible < area {
                        clipped_pixels += area - visible;
                        clipped_left = clipped_left.min(u32::try_from(left).unwrap_or(0));
                        clipped_top = clipped_top.min(u32::try_from(top).unwrap_or(0));
                        clipped_right = clipped_right.max(u32::try_from(right).unwrap_or(0));
                        clipped_bottom = clipped_bottom.max(u32::try_from(bottom).unwrap_or(0));
                    }
                }
                let weight = f64::from(alpha);
                let center_x = f64::from(sample_x) + f64::from(run_width) * 0.5;
                let center_y = f64::from(sample_y) + f64::from(run_height) * 0.5;
                total_weight += weight;
                weighted_x += weight * center_x;
                weighted_y += weight * center_y;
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
